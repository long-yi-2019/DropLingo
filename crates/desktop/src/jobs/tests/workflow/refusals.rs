use super::*;
use droplingo_model::OpenAiTranslator;
use serde_json::json;
use std::time::Duration;

fn reply(choice: Value) -> (OpenAiTranslator, std::thread::JoinHandle<()>) {
    let (url, worker) = super::engine::mock_service(choice);
    (
        OpenAiTranslator::new(&url, "fixture", "", Duration::from_secs(3)).unwrap(),
        worker,
    )
}

fn project(mode: &str) -> (Project, Workspace, Jobs, Options) {
    let (p, w, j, mut o) = setup(mode);
    o.review = false;
    fs::write(
        p.script(),
        "label start:\n    \"Hello!\"\n    \"Stay, [guest]?\"\n    \"Goodbye!\"\n",
    )
    .unwrap();
    j.scan(&p.0).unwrap();
    (p, w.with_policy(Default::default()), j, o)
}

fn mixed() -> Value {
    json!({"message":{"content":json!({"translations":[
        {"id":2,"text":"再见！"},{"id":1,"refused":true},{"id":0,"text":"你好！"}
    ]}).to_string()}})
}

#[test]
fn explicit_row_refusal_keeps_original_siblings_and_usage_across_restart() {
    let (p, w, j, o) = project("fast");
    let (model, worker) = reply(mixed());
    let result = j.run_task(&w, &model, o, false, |_| {});
    worker.join().unwrap();
    let task = result.expect("explicit refusal must not stop publication");
    assert!(task.installed);
    assert_eq!(task.usage.requests, 1);
    assert_eq!(serde_json::to_value(&task).unwrap()["refused"], 1);
    let map = Game::open(&p.0).unwrap().read_patch().unwrap().translations;
    assert_eq!(map["Hello!"], "你好！");
    assert_eq!(map["Stay, [guest]?"], "Stay, [guest]?");
    assert_eq!(map["Goodbye!"], "再见！");
    assert_eq!(
        workspace_db(&p)
            .query_row("SELECT count(*) FROM local_answers", [], |r| r
                .get::<_, usize>(0))
            .unwrap(),
        0
    );
    let restarted = Jobs::default();
    restarted.scan(&p.0).unwrap();
    assert_eq!(
        serde_json::to_value(&restarted.tasks(&w).unwrap()[0]).unwrap()["refused"],
        1
    );
}

#[test]
fn whole_response_filter_never_overwrites_a_good_patch_with_only_source() {
    let (p, w, j, mut o) = project("quality");
    j.run_task(&w, &Fake::default(), o.clone(), false, |_| {})
        .unwrap();
    let old = fs::read(p.patch()).unwrap();
    o.reuse = false;
    let (model, worker) =
        reply(json!({"finish_reason":"content_filter","message":{"content":null}}));
    let error = j.run_task(&w, &model, o, false, |_| {}).unwrap_err();
    worker.join().unwrap();
    assert!(error.contains("拒译"), "{error}");
    let task = j.tasks(&w).unwrap().remove(0);
    assert_eq!(serde_json::to_value(&task).unwrap()["refused"], 3);
    assert_eq!(task.stage, "complete");
    assert!(!task.installed);
    assert_eq!(fs::read(p.patch()).unwrap(), old);
}

#[test]
fn retry_refusal_keeps_existing_expert_edit() {
    let (p, w, j, o) = project("expert");
    j.prepare_expert(&w, o.clone(), Intent::Create).unwrap();
    j.edit_row(&w, 1, "留下吧，[guest]？".into(), false)
        .unwrap();
    let (model, worker) = reply(json!({"message":{"refusal":"unable to comply"}}));
    let updated = j.retranslate(&w, &model, &[1], o.clone()).unwrap();
    worker.join().unwrap();
    assert_eq!(updated.refused, 1);
    let row = j.rows(&w, "", "refused", "", 0, 10).unwrap().rows.remove(0);
    assert_eq!(row.target, "留下吧，[guest]？");
    assert!(row.issue.contains("重译"));

    let rebuilt = j.prepare_expert(&w, o, Intent::Replace).unwrap();
    assert_eq!((rebuilt.done, rebuilt.refused), (1, 1));
    let saved = j.rows(&w, "", "refused", "", 0, 10).unwrap().rows.remove(0);
    assert_eq!(saved.target, "留下吧，[guest]？");
    let history = j
        .memory_sources(&w, "expert")
        .unwrap()
        .into_iter()
        .find(|s| s.history && s.current)
        .unwrap();
    let prior = crate::store::memory::load(&p.0.join("user"), &history.id, "expert").unwrap();
    assert_eq!(prior.rows[1].target.as_deref(), Some("留下吧，[guest]？"));
    assert!(prior.rows[1].manual);
}

#[derive(Default)]
struct ReviewTrace {
    sent: Mutex<Vec<(String, Vec<String>)>>,
    fail_review: bool,
}

impl Brain for ReviewTrace {
    fn translate(
        &self,
        _: &[Entry],
        _: &Value,
        _: &dyn Fn() -> bool,
    ) -> Result<Vec<String>, String> {
        unreachable!()
    }
    fn review(
        &self,
        _: &[Entry],
        _: &Value,
        _: &[String],
        _: &dyn Fn() -> bool,
    ) -> Result<Vec<String>, String> {
        unreachable!()
    }
    fn lines(
        &self,
        batch: &[Entry],
        ctx: &Value,
        draft: Option<&[String]>,
        _: &dyn Fn() -> bool,
    ) -> Result<Vec<Option<String>>, String> {
        let phase = if draft.is_none() {
            "translate"
        } else if ctx["polish"] == true {
            "polish"
        } else {
            "review"
        };
        self.sent.lock().unwrap().push((
            phase.to_owned(),
            batch.iter().map(|e| e.source.clone()).collect(),
        ));
        if self.fail_review && phase == "review" {
            return Err("模拟断线".into());
        }
        Ok(batch
            .iter()
            .map(|e| match (phase, e.source.as_str()) {
                ("translate", "Hello!") | ("review", "Stay, [guest]?") | ("polish", "Goodbye!") => {
                    None
                }
                (_, "Stay, [guest]?") => Some("留下吧，[guest]？".into()),
                (_, "Goodbye!") => Some("再见！".into()),
                _ => Some("其它".into()),
            })
            .collect())
    }
}

#[test]
fn a_filtered_first_batch_does_not_stop_later_batches_or_supply_reuse() {
    for mode in ["fast", "quality", "expert"] {
        let (p, w, j, mut o) = project(mode);
        o.batch_size = 1;
        o.concurrency = 1;
        o.polish = false;
        let trace = ReviewTrace::default();
        let task = j.run_task(&w, &trace, o, false, |_| {}).unwrap();
        assert_eq!((task.done, task.refused), (3, 1), "{mode}");
        assert_eq!(task.installed, mode != "expert");
        let sent = trace.sent.lock().unwrap();
        assert_eq!(sent.len(), 3);
        for ((stage, rows), expected) in sent.iter().zip(["Hello!", "Stay, [guest]?", "Goodbye!"]) {
            assert_eq!(stage, "translate");
            assert_eq!(rows, &[expected]);
        }
        let db = crate::store::Store::open(&p.0.join("user"), &p.0.join("game"), mode).unwrap();
        let snapshot = db.snapshot().unwrap().unwrap();
        assert_eq!(snapshot.rows[0].target, None);
        assert_eq!(snapshot.rows[2].target.as_deref(), Some("再见！"));
    }
}

#[test]
fn review_interruption_never_queues_declined_lines_for_review_or_polish() {
    let (p, w, j, mut o) = project("expert");
    o.review = true;
    o.polish = true;
    let crash = ReviewTrace {
        fail_review: true,
        ..Default::default()
    };
    let err = j
        .run_task(&w, &crash, o.clone(), false, |_| {})
        .unwrap_err();
    assert!(err.contains("模拟断线"));
    let restart = Jobs::default();
    restart.scan(&p.0).unwrap();
    let trace = ReviewTrace::default();
    let status = restart.run_task(&w, &trace, o, true, |_| {}).unwrap();
    assert_eq!((status.refused, status.done), (3, 3));
    let rows = restart.rows(&w, "", "refused", "", 0, 20).unwrap().rows;
    assert_eq!(
        (
            rows[0].target.as_str(),
            rows[1].target.as_str(),
            rows[2].target.as_str()
        ),
        ("Hello!", "留下吧，[guest]？", "再见！")
    );
    assert!(rows[1].issue.contains("校对") && rows[2].issue.contains("精校"));
    let sent = trace.sent.lock().unwrap();
    assert!(sent
        .iter()
        .all(|(stage, rows)| stage != "translate" && !rows.iter().any(|s| s == "Hello!")));
    assert!(sent
        .iter()
        .any(|(stage, rows)| stage == "polish" && rows == &["Goodbye!"]));
    assert_eq!(
        restart
            .edit_row(&w, 0, "您好！".into(), false)
            .unwrap()
            .refused,
        2
    );
}

#[test]
fn interrupted_draft_write_rolls_back_refusal_and_siblings_together() {
    let (p, w, j, mut o) = project("expert");
    o.review = true;
    j.prepare_expert(&w, o.clone(), Intent::Create).unwrap();
    let db = workspace_db(&p);
    db.execute_batch(
        "CREATE TRIGGER reject_draft BEFORE INSERT ON review_queue
         BEGIN SELECT RAISE(ABORT, 'simulated storage failure'); END;",
    )
    .unwrap();
    let trace = ReviewTrace::default();
    assert!(j.run_task(&w, &trace, o, true, |_| {}).is_err());
    assert_eq!(trace.sent.lock().unwrap().len(), 1);
    let task = j.tasks(&w).unwrap().remove(0);
    assert_eq!((task.done, task.refused), (0, 0));
}

#[test]
fn offline_repair_before_resume_is_not_overwritten_by_polish() {
    let (p, w, j, mut o) = project("quality");
    o.review = true;
    o.polish = true;
    let crash = ReviewTrace {
        fail_review: true,
        ..Default::default()
    };
    let err = j
        .run_task(&w, &crash, o.clone(), false, |_| {})
        .unwrap_err();
    assert!(err.contains("模拟断线"));
    let edited = j.save_refused(&w, "quality", 0, "您好！".into()).unwrap();
    assert_eq!(edited.refused, 0);
    let trace = ReviewTrace::default();
    j.run_task(&w, &trace, o, true, |_| {}).unwrap();
    let patch = Game::open(&p.0).unwrap().read_patch().unwrap();
    assert_eq!(patch.translations["Hello!"], "您好！");
    let sent = trace.sent.lock().unwrap();
    assert!(sent
        .iter()
        .all(|(_, rows)| !rows.iter().any(|s| s == "Hello!")));
    assert!(sent.iter().any(|(stage, _)| stage == "polish"));
}

#[test]
fn automatic_mode_can_repair_offline_without_touching_healthy_rows_or_drafts() {
    for mode in ["fast", "quality"] {
        let (p, w, j, o) = project(mode);
        let (model, worker) = reply(mixed());
        j.run_task(&w, &model, o, false, |_| {}).unwrap();
        worker.join().unwrap();
        let old = fs::read(p.patch()).unwrap();
        let offline = Workspace::new(p.0.join("user"), "", "");
        let rows = j.refused_rows(&offline, mode, 0).unwrap();
        assert_eq!((rows.total, rows.rows[0].id), (1, 1));
        assert!(j.save_refused(&offline, mode, 0, "改错行".into()).is_err());
        assert!(j
            .save_refused(&offline, mode, 1, "漏掉占位符".into())
            .is_err());
        let fixed = j
            .save_refused(&offline, mode, 1, "留下来吧，[guest]？".into())
            .unwrap();
        assert_eq!(fixed.refused, 0);
        assert!(!fixed.installed);
        assert_eq!(fs::read(p.patch()).unwrap(), old);
        let next = Jobs::default();
        next.scan(&p.0).unwrap();
        assert!(next.publish_repairs(&offline, "expert").is_err());
        next.publish_repairs(&offline, mode).unwrap();
        assert!(!next
            .tasks(&offline)
            .unwrap()
            .iter()
            .any(|t| t.options.mode == "expert"));
        let map = Game::open(&p.0).unwrap().read_patch().unwrap().translations;
        assert_eq!(map["Stay, [guest]?"], "留下来吧，[guest]？");
        assert_eq!(map["Goodbye!"], "再见！");
        assert_eq!(next.get_usage(&offline).unwrap().requests, 1);
    }
}

#[test]
fn live_preview_excludes_declined_lines_on_the_http_progress_channel() {
    let (_p, w, jobs, options) = project("fast");
    let (model, worker) = reply(mixed());
    let mut last = None;
    jobs.run_with_preview(&w, &model, options, false, true, |p| {
        let event = serde_json::to_value(&p).unwrap();
        assert!(!event.to_string().contains("[guest]"));
        if let Some(lines) = event["preview"].as_array() {
            last = Some(
                lines
                    .iter()
                    .map(|r| r["target"].as_str().unwrap().to_string())
                    .collect::<Vec<_>>(),
            );
        }
    })
    .unwrap();
    worker.join().unwrap();
    assert_eq!(last.unwrap(), ["你好！", "再见！"]);
}
