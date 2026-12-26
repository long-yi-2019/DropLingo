use droplingo_model::trial::Meter;
use rusqlite::{params, Connection, TransactionBehavior};
use serde::Deserialize;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

const DB: &str = "无法保存评测用量，已停止。";
#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    pub calls: u64,
    pub tokens: u64,
    // Rate in thousandths of a yuan per million tokens (= nanoyuan/token).
    #[serde(default)]
    pub nanoyuan: u64,
    #[serde(default)]
    pub input_rate: u64,
    #[serde(default)]
    pub output_rate: u64,
}

impl Limits {
    fn cost(&self, input: u64, output: u64) -> Result<u64, String> {
        input
            .checked_mul(self.input_rate)
            .and_then(|a| a.checked_add(output.checked_mul(self.output_rate)?))
            .filter(|&n| n <= i64::MAX as u64)
            .ok_or("计费溢出。".into())
    }
}
pub fn persistent(path: &std::path::Path) -> Result<Connection, String> {
    let name = path.to_string_lossy();
    if name.trim().is_empty()
        || name.to_ascii_lowercase().starts_with("file:")
        || name == ":memory:"
    {
        return Err(DB.into());
    }
    let db = Connection::open(path).map_err(|_| DB)?;
    if db.path().is_none_or(str::is_empty) {
        return Err(DB.into());
    }
    Ok(db)
}

#[derive(Clone)]
pub struct Ledger {
    db: Arc<Mutex<Connection>>,
    pending: Arc<Mutex<std::collections::HashSet<u64>>>,
    limits: Limits,
    model: String,
    arm: String,
}
impl Ledger {
    pub fn for_arm(&self, arm: &str) -> Self {
        Self {
            arm: arm.into(),
            ..self.clone()
        }
    }
    pub fn open(db: Connection, limits: Limits, model: &str, arm: &str) -> Result<Self, String> {
        if limits.calls == 0
            || limits.tokens == 0
            || (limits.nanoyuan > 0 && (limits.input_rate == 0 || limits.output_rate == 0))
        {
            return Err("必须设置请求与 Token 上限，金额预算还需输入输出价格。".into());
        }
        db.execute_batch(
            "PRAGMA synchronous=FULL;
            CREATE TABLE IF NOT EXISTS requests(
                id INTEGER PRIMARY KEY, model TEXT NOT NULL, arm TEXT NOT NULL, task TEXT NOT NULL,
                input INTEGER NOT NULL, output INTEGER NOT NULL, cost INTEGER NOT NULL, ms INTEGER
            );",
        )
        .map_err(|_| DB)?;
        if !db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM pragma_table_info('requests') WHERE name='cached')",
                [],
                |r| r.get::<_, bool>(0),
            )
            .map_err(|_| DB)?
        {
            db.execute("ALTER TABLE requests ADD COLUMN cached INTEGER", [])
                .map_err(|_| DB)?;
        }
        Ok(Self {
            db: Arc::new(Mutex::new(db)),
            pending: Default::default(),
            limits,
            model: model.to_string(),
            arm: arm.to_string(),
        })
    }
}
impl Meter for Ledger {
    fn reserve(&self, task: &str, bytes: usize, cap: u32) -> Result<u64, String> {
        let mut db = self.db.lock().map_err(|_| DB)?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| DB)?;
        // UTF-8 request bytes plus chat framing, not an average tokens/character estimate.
        let input = (bytes as u64).checked_add(512).ok_or(DB)?;
        let output = u64::from(cap);
        let cost = self.limits.cost(input, output)?;
        let (calls,tokens,charged,uncertain):(u64,u64,u64,u64)=tx.query_row(
            "SELECT count(*),coalesce(sum(input+output),0),coalesce(sum(cost),0),count(*)-count(ms) FROM requests",[],
            |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).map_err(|_|DB)?;
        let mut pending = self.pending.lock().map_err(|_| DB)?;
        if uncertain != pending.len() as u64 || pending.len() >= 4 {
            return Err("存在未结算的模型请求。请核对服务商账单后再安排预算。".into());
        }
        if calls >= self.limits.calls
            || tokens.saturating_add(input).saturating_add(output) > self.limits.tokens
            || (self.limits.nanoyuan > 0 && charged.saturating_add(cost) > self.limits.nanoyuan)
        {
            return Err("剩余预算不足以覆盖下一次请求，已停止。".into());
        }
        tx.execute(
            "INSERT INTO requests(model,arm,task,input,output,cost) VALUES(?,?,?,?,?,?)",
            params![self.model, self.arm, task, input, output, cost],
        )
        .map_err(|_| DB)?;
        let id = tx.last_insert_rowid();
        tx.commit().map_err(|_| DB)?;
        pending.insert(id as u64);
        Ok(id as u64)
    }

    fn settle(&self, id: u64, input: u64, output: u64, elapsed: Duration) -> Result<(), String> {
        self.settle_cached(id, input, output, elapsed, None)
    }
    fn settle_cached(
        &self,
        id: u64,
        input: u64,
        output: u64,
        elapsed: Duration,
        cached: Option<u64>,
    ) -> Result<(), String> {
        let db = self.db.lock().map_err(|_| DB)?;
        let mut pending = self.pending.lock().map_err(|_| DB)?;
        if !pending.remove(&id) {
            return Err(DB.into());
        }
        let cost = self.limits.cost(input, output)?;
        // Preserve the reported totals even if the provider exceeded a cap.
        // A NULL completion time leaves the row blocked for reconciliation.
        let settled: bool = db
            .query_row(
                "UPDATE requests SET input=?1,output=?2,cost=?3,cached=?8,
             ms=CASE WHEN input>=?1 AND output>=?2 THEN ?4 END
             WHERE id=?5 AND ms IS NULL AND model=?6 AND arm=?7
             RETURNING ms IS NOT NULL",
                params![
                    input,
                    output,
                    cost,
                    elapsed.as_millis() as u64,
                    id,
                    self.model,
                    self.arm,
                    cached.filter(|v| *v <= input)
                ],
                |row| row.get(0),
            )
            .map_err(|_| DB)?;
        if !settled {
            return Err("用量超出预留值，已保留接口返回的用量并停止。".into());
        }
        Ok(())
    }

    fn abandon(&self, id: u64) {
        // Leave the persistent row unresolved. Existing requests may still
        // settle, but reserve() must see an orphan even in this same process.
        if let Ok(mut pending) = self.pending.lock() {
            pending.remove(&id);
        }
    }
}
#[cfg(test)]
#[path = "../../../model/tests/support/mod.rs"]
mod support;

#[cfg(test)]
mod tests {
    use super::*;
    fn limits() -> Limits {
        Limits {
            calls: 3,
            tokens: 5000,
            nanoyuan: 5_000_000,
            input_rate: 1000,
            output_rate: 2000,
        }
    }
    #[test]
    fn reserve_before_requests_account_across_restarts_and_keep_unknown_charges() {
        let db = Ledger::open(
            Connection::open_in_memory().unwrap(),
            limits(),
            "model",
            "A",
        )
        .unwrap();
        assert!(db.reserve("translate", 5000, 1000).is_err());
        let id = db.reserve("translate", 1000, 1000).unwrap();
        assert!(db.reserve("translate", 1000, 1000).is_err());
        db.settle(id, 600, 200, Duration::from_millis(21)).unwrap();
        assert!(db.settle(id, 1, 1, Duration::default()).is_err());
        let second = db.reserve("review", 1000, 1000).unwrap();
        assert_ne!(id, second);
        let reopened = Ledger::open(
            Arc::into_inner(db.db).unwrap().into_inner().unwrap(),
            limits(),
            "model2",
            "D",
        )
        .unwrap();
        assert!(reopened.reserve("judge", 500, 300).is_err());
    }
    #[test]
    fn temporary_ledgers_cannot_reset_a_real_budget() {
        for name in ["", ":memory:", "file:test?mode=memory", "file::memory:"] {
            assert!(persistent(std::path::Path::new(name)).is_err());
        }
    }

    #[test]
    fn concurrent_in_flight_reservations_count_before_completion() {
        let mut l = limits();
        l.calls = 2;
        let a = Ledger::open(Connection::open_in_memory().unwrap(), l, "m", "A").unwrap();
        let b = a.for_arm("B");
        let id = a.reserve("translate", 10, 100).unwrap();
        let j = b.reserve("translate", 10, 100).unwrap();
        assert!(b.reserve("translate", 10, 100).is_err());
        b.settle(j, 10, 10, Duration::default()).unwrap();
        a.settle(id, 10, 10, Duration::default()).unwrap();
    }

    #[test]
    fn unresolved_call_blocks_siblings_but_existing_calls_can_still_settle() {
        for response in [support::http(503, "{}"), support::http(200, "{}")] {
            let mut l = limits();
            l.tokens = 100_000;
            l.nanoyuan = 0;
            let a = Ledger::open(Connection::open_in_memory().unwrap(), l, "m", "A").unwrap();
            let b = a.for_arm("B");
            let first = b.reserve("translate", 100, 100).unwrap();
            let (result, sent) = support::serve(&[response], |base| {
                droplingo_model::OpenAiTranslator::new(&base, "m", "", Duration::from_secs(3))
                    .unwrap()
                    .with_trial("m", 100, Arc::new(a))
                    .unwrap()
                    .assess(serde_json::json!({}))
            });
            assert!(result.is_err());
            assert_eq!(sent.len(), 1);
            assert_eq!(sent[0].body["max_tokens"], 100);
            assert!(!sent[0].headers.contains("Authorization"));
            assert!(b.reserve("translate", 10, 100).is_err());
            b.settle(first, 20, 30, Duration::from_millis(1)).unwrap();
            assert!(b.reserve("translate", 10, 100).is_err());
        }
    }

    #[test]
    fn overrun_records_actual_usage_and_stops_new_calls_immediately() {
        let a = Ledger::open(Connection::open_in_memory().unwrap(), limits(), "m", "A").unwrap();
        let id = a.reserve("translate", 10, 100).unwrap();
        assert!(a.settle(id, 35, 120, Duration::from_millis(9)).is_err());
        let retained: (u64, u64, u64, Option<u64>) =
            a.db.lock()
                .unwrap()
                .query_row(
                    "SELECT input,output,cost,ms FROM requests WHERE id=?1",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .unwrap();
        assert_eq!(retained, (35, 120, 275_000, None));
        assert!(a.for_arm("B").reserve("judge", 10, 100).is_err());
        assert!(a.settle(id, 35, 20, Duration::default()).is_err());
    }
    #[test]
    fn caps_work_with_only_a_user_confirmed_token_budget() {
        let mut limits = limits();
        limits.nanoyuan = 0;
        limits.input_rate = 0;
        limits.output_rate = 0;
        limits.calls = 1;
        let db = Ledger::open(Connection::open_in_memory().unwrap(), limits, "m", "A").unwrap();
        let id = db.reserve("translate", 50, 200).unwrap();
        db.settle(id, 2, 3, Duration::default()).unwrap();
        assert!(db.reserve("translate", 50, 200).is_err());
    }
}
