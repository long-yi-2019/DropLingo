//! Private, offline recovery regression. The test uses only the reviewed
//! scripts and the packaged local reader. No game executable or API client.
use droplingo_core::{control_ranges, validate, Entry, Game};
use droplingo_desktop::jobs::{
    tasks::{Brain, Options, Workspace},
    Jobs,
};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::Instant,
};

const TOTAL: usize = 46_490;
const FAULTS: usize = 48;
const DISCONNECT: &str = "模拟补译请求已发出，响应前断网";
const BROKEN: &str = "控制符已丢失";

#[derive(Default)]
struct Record {
    sent: HashSet<String>,
    // The first failure can recover in the group retry, the second in the
    // isolated retry, the third at the end. The fourth is never repairable.
    failures: HashMap<String, usize>,
    retries: HashMap<String, usize>,
    bad_reviews: HashSet<String>,
    disconnected: bool,
}
#[derive(Default)]
struct Faulty(Mutex<Record>);

impl Brain for Faulty {
    fn translate(
        &self,
        rows: &[Entry],
        ctx: &Value,
        _: &dyn Fn() -> bool,
    ) -> Result<Vec<String>, String> {
        let mut r = self.0.lock().unwrap();
        let repair = ctx["repair"] == true;
        if !repair
            && rows.len() > 1
            && r.failures.len() < FAULTS
            && r.sent.len() >= r.failures.len() * 900
        {
            if let Some(row) = rows
                .iter()
                .find(|row| !control_ranges(&row.source).unwrap().is_empty())
            {
                let consecutive = r.failures.len() % 4 + 1;
                r.failures.insert(row.source.clone(), consecutive);
            }
        }
        let answers = rows
            .iter()
            .map(|row| {
                let source = &row.source;
                let count = r.failures.get(source).copied().unwrap_or_default();
                let attempt = if repair {
                    assert!(
                        count > 0 && r.sent.contains(source),
                        "valid sibling sent to repair"
                    );
                    let n = r.retries.entry(source.clone()).or_default();
                    *n += 1;
                    let attempt = *n;
                    if attempt == 3 {
                        assert_eq!(
                            r.sent.len(),
                            TOTAL,
                            "final repair before initial translation finished"
                        );
                    }
                    attempt
                } else {
                    assert!(
                        r.sent.insert(source.clone()),
                        "repeated initial translation"
                    );
                    0
                };
                if attempt < count {
                    BROKEN.into()
                } else {
                    format!("译{source}")
                }
            })
            .collect();
        // A sent request may already be charged. Simulate a lost response
        // after recording its row IDs, without undoing its retry counter.
        if repair && r.sent.len() >= 1000 && !r.disconnected {
            r.disconnected = true;
            return Err(DISCONNECT.into());
        }
        Ok(answers)
    }
    fn review(
        &self,
        rows: &[Entry],
        _: &Value,
        drafts: &[String],
        _: &dyn Fn() -> bool,
    ) -> Result<Vec<String>, String> {
        let mut r = self.0.lock().unwrap();
        Ok(rows
            .iter()
            .zip(drafts)
            .map(|(row, draft)| {
                let source = &row.source;
                if r.bad_reviews.len() < 10
                    && !r.failures.contains_key(source)
                    && !control_ranges(source).unwrap().is_empty()
                {
                    r.bad_reviews.insert(source.clone());
                    BROKEN.into()
                } else {
                    draft.clone()
                }
            })
            .collect())
    }
}

struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        // Only our own copy of the archive, also when an assertion fails.
        let _ = fs::remove_file(self.0.join("game/archive.rpa"));
    }
}
fn copy_scripts(from: &Path, to: &Path) {
    fs::create_dir(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let f = entry.unwrap();
        let kind = f.file_type().unwrap();
        let target = to.join(f.file_name());
        if kind.is_dir() {
            copy_scripts(&f.path(), &target)
        } else if kind.is_file()
            && matches!(
                target.extension().and_then(|s| s.to_str()),
                Some("rpy" | "rpa" | "rpyc" | "rpym" | "rpymc")
            )
        {
            fs::copy(f.path(), target).unwrap();
        }
    }
}
fn stage() -> Fixture {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
    let worker = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join("worker");
    fs::create_dir_all(&worker).unwrap();
    for f in fs::read_dir(root.join("worker")).unwrap() {
        let f = f.unwrap();
        if f.file_type().unwrap().is_file() {
            fs::copy(f.path(), worker.join(f.file_name())).unwrap();
        }
    }
    let src = root.join("v082-game/project");
    let path = root.join(format!("v084-faults-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let fixture = Fixture(path);
    copy_scripts(&src.join("game"), &fixture.0.join("game"));
    fs::create_dir(fixture.0.join("renpy")).unwrap();
    for name in ["config.py", "parser.py", "vc_version.py"] {
        fs::copy(
            src.join("renpy").join(name),
            fixture.0.join("renpy").join(name),
        )
        .unwrap();
    }
    fixture
}

#[test]
#[ignore = "requires the reviewed local 0.4.7 game fixture and prepared target/worker"]
fn quality_resumes_repairs_and_preserves_every_control_sequence() {
    let copy = stage();
    let clock = Instant::now();
    let workspace = Workspace::new(copy.0.join("profile"), "offline", "faults");
    let options = Options {
        mode: "quality".into(),
        review: true,
        concurrency: 1,
        ..Default::default()
    };
    let model = Faulty::default();
    let jobs = Jobs::default();
    let info = jobs.scan(&copy.0).unwrap();
    assert_eq!((info.count, info.compatibility.excluded.len()), (TOTAL, 14));
    let result = jobs.run_task(&workspace, &model, options.clone(), false, |_| {});
    assert_eq!(result.unwrap_err(), DISCONNECT);
    let done = jobs.tasks(&workspace).unwrap()[0].done;
    assert!((1000..TOTAL).contains(&done));
    println!("offline outage done={done} elapsed={:?}", clock.elapsed());
    drop(jobs);

    let jobs = Jobs::default();
    assert!(!jobs.scan(&copy.0).unwrap().installed);
    let task = jobs
        .run_task(&workspace, &model, options, true, |_| {})
        .unwrap();
    assert!(task.installed && task.done == TOTAL);
    let r = model.0.lock().unwrap();
    assert_eq!(r.sent.len(), TOTAL);
    assert_eq!(r.failures.len(), FAULTS);
    assert_eq!(r.bad_reviews.len(), 10);
    assert_eq!(r.retries.len(), FAULTS);
    let patch = Game::open(&copy.0).unwrap().read_patch().unwrap();
    assert_eq!(patch.translations.len(), TOTAL);
    assert!(info
        .compatibility
        .excluded
        .iter()
        .all(|s| !patch.translations.contains_key(s)));
    for (source, target) in &patch.translations {
        assert!(r.sent.contains(source));
        validate(source, target).unwrap();
        let count = r.failures.get(source).copied().unwrap_or_default();
        assert_eq!(
            r.retries.get(source).copied().unwrap_or_default(),
            count.min(3)
        );
        if count == 4 {
            assert!(target == source);
        } else {
            assert!(
                target == &format!("译{source}"),
                "a valid draft was replaced"
            );
        }
    }
    assert_eq!(task.recovery.queued, 0);
    assert_eq!(task.recovery.repaired, FAULTS * 3 / 4);
    assert_eq!(task.recovery.unresolved, FAULTS / 4);
    assert_eq!(task.refused, FAULTS / 4);
    jobs.uninstall().unwrap();
    assert!(!jobs.scan(&copy.0).unwrap().installed);
    println!(
        "offline complete initial={} retries={} bad_reviews={} fixed={} unresolved={} elapsed={:?}",
        r.sent.len(),
        r.retries.values().sum::<usize>(),
        r.bad_reviews.len(),
        task.recovery.repaired,
        task.recovery.unresolved,
        clock.elapsed()
    );
}
