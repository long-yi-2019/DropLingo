use super::*;
use droplingo_model::{forecast::Predictor, performance::Attempt};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use std::sync::{Arc, Mutex};

#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct History {
    pub curves: BTreeMap<Stage, Predictor>,
    pub attempts: u64,
    pub retries: u64,
}
#[derive(Default)]
struct State {
    history: History,
    current: u64,
    elapsed: u64,
    throttled: bool,
}
#[derive(Clone, Default)]
pub(in crate::jobs::tasks) struct Tracker(Arc<Mutex<State>>);
impl Tracker {
    pub(super) fn load(root: &Path, key: &str) -> Self {
        let history = Connection::open_with_flags(
            root.join("performance.sqlite3"),
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .ok()
        .and_then(|db| read(&db, key))
        .unwrap_or_default();
        Self(Arc::new(Mutex::new(State {
            history,
            ..Default::default()
        })))
    }

    pub(super) fn snapshot(&self) -> (History, u64, u64, bool) {
        let state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        (
            state.history.clone(),
            state.current,
            state.elapsed,
            state.throttled,
        )
    }

    pub(super) fn recorder(
        &self,
        root: &Path,
        key: String,
        fast: bool,
    ) -> impl Fn(Attempt) + Send + Sync + 'static {
        let memory = self.0.clone();
        // Optional performance data must never disable billing or discard a paid draft.
        let file = Mutex::new(writer(root).ok());
        move |event| {
            let Ok(mut state) = memory.lock() else { return };
            state.elapsed = state.elapsed.saturating_add(event.elapsed_ms);
            state.throttled = event.throttled;
            if event.success && event.actual.is_some_and(|a| a.input > 0 && a.output > 0) {
                state.current += 1;
            }
            if let Ok(mut conn) = file.lock() {
                if let Some(db) = conn.as_mut() {
                    if let Ok(tx) =
                        db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
                    {
                        // Other games may share this provider. Merge only the new observation.
                        let mut next = read(&tx, &key).unwrap_or_else(|| state.history.clone());
                        next.update(event, fast);
                        if let Ok(payload) = serde_json::to_string(&next) {
                            if tx
                                .execute(
                                    "INSERT OR REPLACE INTO profiles(scope,stats) VALUES(?1,?2)",
                                    params![key, payload],
                                )
                                .is_ok()
                                && tx.commit().is_ok()
                            {
                                state.history = next;
                                return;
                            }
                        }
                    }
                }
                // A busy or read-only history should not add latency to every future batch.
                *conn = None;
            }
            state.history.update(event, fast);
        }
    }
}

fn writer(root: &Path) -> rusqlite::Result<Connection> {
    let db = Connection::open(root.join("performance.sqlite3"))?;
    db.busy_timeout(std::time::Duration::from_millis(100))?;
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS profiles(scope TEXT PRIMARY KEY,stats TEXT NOT NULL)",
    )?;
    Ok(db)
}
fn read(db: &Connection, key: &str) -> Option<History> {
    let data: String = db
        .query_row(
            "SELECT stats FROM profiles WHERE scope=?1 AND length(stats)<65536",
            [key],
            |r| r.get(0),
        )
        .optional()
        .ok()??;
    let history: History = serde_json::from_str(&data).ok()?;
    (history.retries <= history.attempts && history.curves.values().all(Predictor::valid))
        .then_some(history)
}
impl History {
    fn update(&mut self, event: Attempt, fast: bool) {
        self.attempts = self.attempts.saturating_add(1);
        self.retries = self.retries.saturating_add(u64::from(event.retry));
        if let Some(actual) = event.actual.filter(|_| event.success && !event.throttled) {
            self.curves
                .entry(event.stage)
                .or_default()
                .observe(event.work.baseline(event.stage, fast), actual);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use droplingo_model::forecast::Actual;
    #[test]
    fn learned_cache_and_time_survive_reopening_without_retaining_text() {
        let root = std::env::temp_dir().join(format!("perf-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let key = "test-provider-hash";
        let event = Attempt {
            stage: Stage::Translate,
            work: Workload {
                rows: 1,
                chars: 8,
                source: 2,
                answer: 11,
            },
            actual: Some(Actual {
                input: 523,
                output: 24,
                cached: Some(200),
                ms: 733,
            }),
            retry: false,
            throttled: false,
            success: true,
            elapsed_ms: 733,
        };
        let f = event.work.baseline(event.stage, true);
        {
            let tracker = Tracker::load(&root, key);
            let save = tracker.recorder(&root, key.to_string(), true);
            for _ in 0..9 {
                save(event);
            }
            assert_eq!(tracker.0.lock().unwrap().current, 9);
        }
        let t = Tracker::load(&root, key);
        let s = t.0.lock().unwrap();
        assert_eq!(s.current, 0);
        let pred = s.history.curves[&Stage::Translate].predict(f);
        assert!(pred.samples >= 9 && pred.cached.unwrap() > 0.);
        assert!(Tracker::load(&root, "other")
            .0
            .lock()
            .unwrap()
            .history
            .curves
            .is_empty());
        std::fs::remove_file(root.join("performance.sqlite3")).unwrap();
    }
}
