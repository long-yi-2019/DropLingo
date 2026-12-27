use super::*;
use crate::jobs::tasks::{Brain, Options, Workspace};
use serde_json::Value;
use std::{sync::mpsc, time::Duration};

const SCRIPT: &str = r#"label slow:
    "Slow [name]"
    "Second"
    return
label fast:
    "Fast"
    return
"#;

struct Independent {
    calls: Mutex<Vec<String>>,
    started: mpsc::Sender<()>,
    wait_started: Mutex<mpsc::Receiver<()>>,
    release: Mutex<Option<mpsc::Receiver<()>>>,
}

impl Independent {
    fn new(release: Option<mpsc::Receiver<()>>) -> Self {
        let (started, wait_started) = mpsc::channel();
        Self {
            calls: Mutex::default(),
            started,
            wait_started: Mutex::new(wait_started),
            release: Mutex::new(release),
        }
    }
}

impl Brain for Independent {
    fn translate(
        &self,
        batch: &[Entry],
        _: &Value,
        _: &dyn Fn() -> bool,
    ) -> Result<Vec<String>, String> {
        self.calls.lock().unwrap().push(batch[0].source.clone());
        if batch[0].source == "Fast" {
            self.wait_started
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(3))
                .map_err(|_| "the requests never overlapped")?;
            return Ok(vec!["快批次".into()]);
        }
        self.started.send(()).unwrap();
        if let Some(release) = self.release.lock().unwrap().take() {
            // Simulate a provider that cannot cancel an in-flight request.
            // A bounded fallback makes a join-before-checkpoint bug observable.
            let _ = release.recv_timeout(Duration::from_secs(3));
        }
        Ok(vec!["慢批次 [name]".into(), "第二行".into()])
    }

    fn review(
        &self,
        _: &[Entry],
        _: &Value,
        _: &[String],
        _: &dyn Fn() -> bool,
    ) -> Result<Vec<String>, String> {
        Ok(vec!["遗漏变量".into()])
    }
}

#[test]
fn pause_keeps_the_first_finished_batch_even_when_the_earlier_request_is_in_flight() {
    stop_after_fast_batch(Jobs::pause, "已暂停汉化。");
}

#[test]
fn cancellation_does_not_commit_late_parallel_responses() {
    stop_after_fast_batch(Jobs::cancel, CANCELLED);
}

fn stop_after_fast_batch(stop: fn(&Jobs) -> Result<(), String>, expected: &str) {
    let project = Project::new();
    fs::write(project.script(), SCRIPT).unwrap();
    let root = Workspace::new(project.0.join("user"), "http://127.0.0.1:9000", "demo");
    let options = Options {
        concurrency: 2,
        ..Default::default()
    };
    let jobs = Jobs::default();
    jobs.scan(&project.0).unwrap();
    let (release, wait) = mpsc::channel();
    let model = Independent::new(Some(wait));
    let mut commits = Vec::new();
    let error = jobs
        .run_task(&root, &model, options.clone(), false, |p| {
            if p.done > 0 {
                commits.push(p.done);
                stop(&jobs).unwrap();
                let _ = release.send(());
            }
        })
        .unwrap_err();
    assert_eq!(error, expected);
    assert_eq!(commits, [1]);
    assert!(!project.patch().exists());
    drop(jobs);
    let jobs = Jobs::default();
    jobs.scan(&project.0).unwrap();
    assert_eq!(jobs.tasks(&root).unwrap()[0].done, 1);
    model.calls.lock().unwrap().clear();
    let task = jobs.run_task(&root, &model, options, true, |_| {}).unwrap();
    assert!(task.installed);
    assert_eq!(task.done, 3);
    assert_eq!(*model.calls.lock().unwrap(), ["Slow [name]"]);
}

#[test]
fn a_failed_parallel_review_keeps_a_valid_draft_and_its_sibling() {
    let project = Project::new();
    fs::write(project.script(), SCRIPT).unwrap();
    let root = Workspace::new(project.0.join("user"), "http://127.0.0.1:9000", "demo");
    let options = Options {
        mode: "quality".into(),
        concurrency: 2,
        review: true,
        ..Default::default()
    };
    let jobs = Jobs::default();
    jobs.scan(&project.0).unwrap();
    let model = Independent::new(None);
    let task = jobs
        .run_task(&root, &model, options, false, |_| {})
        .unwrap();
    assert!(task.installed);
    assert_eq!(task.done, 3);
    let patch = fs::read_to_string(project.patch()).unwrap();
    assert!(
        patch.contains("慢批次 [name]") && patch.contains("快批次") && !patch.contains("遗漏变量")
    );
}

#[test]
fn live_preview_uses_only_committed_batches_in_completion_order() {
    let project = Project::new();
    fs::write(project.script(), SCRIPT).unwrap();
    let w = Workspace::new(project.0.join("user"), "", "demo");
    let options = Options {
        concurrency: 2,
        ..Default::default()
    };
    let jobs = Jobs::default();
    jobs.scan(&project.0).unwrap();
    let (release, wait) = mpsc::channel();
    let model = Independent::new(Some(wait));
    let mut snapshots = Vec::new();
    jobs.run_with_preview(&w, &model, options, false, true, |p| {
        if p.stage == "translating" && p.done > 0 {
            let event = serde_json::to_value(p).unwrap();
            snapshots.push(event["preview"].clone());
            let _ = release.send(());
        }
    })
    .unwrap();
    assert_eq!(snapshots[0][0]["target"], "快批次");
    assert_eq!(snapshots[0].as_array().unwrap().len(), 1);
    assert_eq!(snapshots[1][1]["target"], "慢批次 [name]");
    assert_eq!(snapshots[1][2]["target"], "第二行");
}
