use super::*;
#[derive(Default)]
struct BreakMarkup {
    calls: Mutex<Vec<Vec<String>>>,
    fail: usize,
    outage: bool,
    last_outage: bool,
    ruin_review: bool,
}

impl Brain for BreakMarkup {
    fn translate(
        &self,
        rows: &[Entry],
        _: &Value,
        _: &dyn Fn() -> bool,
    ) -> Result<Vec<String>, String> {
        let mut calls = self.calls.lock().unwrap();
        calls.push(rows.iter().map(|r| r.source.clone()).collect());
        if calls.len() == 4 && self.last_outage {
            return Err("最终请求无响应".into());
        }
        if calls.len() == 2 && self.outage {
            return Err("断网".into());
        }
        Ok(rows
            .iter()
            .map(|r| {
                if calls.len() <= self.fail && r.source.contains("[who]") {
                    "坏稿".into()
                } else {
                    format!("译{}", r.source)
                }
            })
            .collect())
    }
    fn review(
        &self,
        _: &[Entry],
        _: &Value,
        drafts: &[String],
        _: &dyn Fn() -> bool,
    ) -> Result<Vec<String>, String> {
        Ok(drafts
            .iter()
            .map(|d| {
                if self.ruin_review {
                    "坏校对".into()
                } else {
                    d.clone()
                }
            })
            .collect())
    }
}
fn fixture(mode: &str) -> (Project, Workspace, Jobs, Options) {
    let (p, w, j, o) = setup(mode);
    fs::write(
        p.script(),
        "label start:\n    \"Here\"\n    \"Hi [who]!\"\n    \"There\"\n",
    )
    .unwrap();
    j.scan(&p.0).unwrap();
    (p, w, j, o)
}
#[test]
fn broken_control_only_retries_its_own_line_then_finishes_without_user_input() {
    for fail in [1, 2, 3, 4] {
        let (p, w, j, o) = fixture("fast");
        let m = BreakMarkup {
            fail,
            ..Default::default()
        };
        let t = j.run_task(&w, &m, o, false, |_| {}).unwrap();
        assert!(t.installed && t.done == 3);
        let calls = m.calls.lock().unwrap();
        assert_eq!(calls.len(), (fail + 1).min(4));
        assert!(calls[1..].iter().all(|v| v == &["Hi [who]!"]));
        let patch = fs::read_to_string(p.patch()).unwrap();
        assert!(patch.contains("译Here") && !patch.contains("坏稿"));
        assert_eq!(patch.contains("译Hi [who]!"), fail < 4);
        assert_eq!(t.refused, usize::from(fail == 4));
    }
}
#[test]
fn interrupted_repair_keeps_valid_siblings_as_drafts_after_reopen() {
    let (p, w, j, o) = fixture("fast");
    let m = BreakMarkup {
        fail: 1,
        outage: true,
        ..Default::default()
    };
    assert_eq!(
        j.run_task(&w, &m, o.clone(), false, |_| {}).unwrap_err(),
        "断网"
    );
    drop(j);
    let j = Jobs::default();
    j.scan(&p.0).unwrap();
    j.run_task(&w, &m, o, true, |_| {}).unwrap();
    assert_eq!(m.calls.lock().unwrap()[2], ["Hi [who]!"]);
    assert!(fs::read_to_string(p.patch()).unwrap().contains("译Here"));
}
#[test]
fn invalid_review_and_polish_cannot_replace_a_good_draft() {
    let (p, w, j, mut o) = fixture("quality");
    o.review = true;
    o.polish = true;
    let m = BreakMarkup {
        ruin_review: true,
        ..Default::default()
    };
    let t = j.run_task(&w, &m, o, false, |_| {}).unwrap();
    assert!(t.installed);
    assert!(fs::read_to_string(p.patch())
        .unwrap()
        .contains("译Hi [who]!"));
}
#[test]
fn manual_repair_only_replaces_the_selected_exception_and_needs_explicit_publish() {
    let (p, w, j, o) = fixture("quality");
    let m = BreakMarkup {
        fail: 4,
        ..Default::default()
    };
    let task = j.run_task(&w, &m, o, false, |_| {}).unwrap();
    assert_eq!(task.recovery.unresolved, 1);
    let original = fs::read(p.patch()).unwrap();
    let id = j.refused_rows(&w, "quality", 0).unwrap().rows[0].id;
    assert!(j.retry_repair(&w, &m, "quality", 0).is_err());
    let task = j.retry_repair(&w, &m, "quality", id).unwrap();
    assert_eq!(
        (task.refused, task.recovery.unresolved, task.installed),
        (0, 0, false)
    );
    assert_eq!(m.calls.lock().unwrap().len(), 5);
    assert_eq!(fs::read(p.patch()).unwrap(), original);
    j.publish_repairs(&w, "quality").unwrap();
    assert!(fs::read_to_string(p.patch())
        .unwrap()
        .contains("译Hi [who]!"));
}
#[test]
fn attempts_and_queue_survive_pause_and_expert_opt_out() {
    for enabled in [true, false] {
        let (p, w, j, mut o) = fixture("expert");
        o.repair_retries = 0;
        o.auto_repair = enabled;
        j.prepare_expert(&w, o.clone(), Intent::Create).unwrap();
        let m = BreakMarkup {
            fail: 1,
            ..Default::default()
        };
        let result = j.run_task(&w, &m, o.clone(), true, |v| {
            if v.done == 3 && v.stage == "translating" {
                j.pause().unwrap();
            }
        });
        assert!(result.is_err());
        drop(j);
        let j = Jobs::default();
        j.scan(&p.0).unwrap();
        let state = j.tasks(&w).unwrap().remove(0);
        assert_eq!(state.recovery.queued, usize::from(enabled));
        let task = j.run_task(&w, &m, o, true, |_| {}).unwrap();
        assert_eq!(task.recovery.repaired, usize::from(enabled));
        assert_eq!(task.recovery.unresolved, usize::from(!enabled));
        assert_eq!(m.calls.lock().unwrap().len(), 1 + usize::from(enabled));
    }
}
#[test]
fn interrupted_final_attempt_never_bills_a_second_final_call_after_restart() {
    let (p, w, j, o) = fixture("fast");
    let m = BreakMarkup {
        fail: 3,
        last_outage: true,
        ..Default::default()
    };
    assert_eq!(
        j.run_task(&w, &m, o.clone(), false, |_| {}).unwrap_err(),
        "最终请求无响应"
    );
    drop(j);
    let j = Jobs::default();
    j.scan(&p.0).unwrap();
    let task = j.run_task(&w, &m, o, true, |_| {}).unwrap();
    assert_eq!(m.calls.lock().unwrap().len(), 4);
    assert_eq!(task.recovery.unresolved, 1);
    assert!(task.installed);
}
#[test]
fn invalid_expert_retry_is_not_a_provider_refusal_and_preserves_manual_work() {
    let (_p, w, j, o) = fixture("expert");
    j.prepare_expert(&w, o.clone(), Intent::Create).unwrap();
    j.edit_row(&w, 1, "您好 [who]！".into(), false).unwrap();
    let m = BreakMarkup {
        fail: usize::MAX,
        ..Default::default()
    };
    j.retranslate(&w, &m, &[1], o).unwrap();
    let row = j.rows(&w, "", "refused", "", 0, 10).unwrap().rows.remove(0);
    assert!(row.issue.contains("格式") && !row.issue.contains("拒译"));
    assert_eq!(row.target, "您好 [who]！");
}

#[test]
fn an_unsuccessful_expert_retry_shows_an_unresolved_original() {
    let (_p, w, j, o) = fixture("expert");
    j.prepare_expert(&w, o.clone(), Intent::Create).unwrap();
    let task = j
        .retranslate(
            &w,
            &BreakMarkup {
                fail: usize::MAX,
                ..Default::default()
            },
            &[1],
            o,
        )
        .unwrap();
    assert_eq!(task.recovery.unresolved, 1);
}
#[test]
fn forecast_includes_the_last_queued_row_until_it_is_resolved() {
    let (p, w, j, mut o) = fixture("fast");
    o.repair_retries = 0;
    let m = BreakMarkup {
        fail: 1,
        ..Default::default()
    };
    let trial = j
        .calibrate(
            &w,
            &m,
            o.clone(),
            crate::jobs::tasks::Calibration {
                batches: 1,
                tokens: 60_000,
                requests: 20,
            },
            |_| {},
        )
        .unwrap();
    assert_eq!(trial.recovery.queued, 1);
    assert_eq!(trial.forecast.unwrap().requests, 1);
    drop(j);
    let j = Jobs::default();
    j.scan(&p.0).unwrap();
    let quote = j.forecast(&w, o.clone(), true, false).unwrap();
    assert_eq!((quote.remaining, quote.requests), (1, 1));
    let mut observed = false;
    j.run_task(&w, &m, o, true, |p| {
        if p.stage == "repairing" && p.recovery.queued > 0 {
            let f = p.forecast.unwrap();
            observed = f.requests == 1 && f.tokens > 0 && f.seconds > 0;
        }
    })
    .unwrap();
    assert!(observed);
}

#[test]
fn live_preview_excludes_fallbacks_until_a_repair_is_committed() {
    for fail in [3, 4] {
        let (_p, w, jobs, options) = fixture("fast");
        let model = BreakMarkup {
            fail,
            ..Default::default()
        };
        let mut last = Vec::new();
        jobs.run_with_preview(&w, &model, options, false, true, |p| {
            let event = serde_json::to_value(&p).unwrap();
            if let Some(lines) = event["preview"].as_array() {
                assert!(!event.to_string().contains("坏稿"));
                assert!(lines.iter().all(|r| r["source"] != r["target"]));
                last = lines.clone();
            }
        })
        .unwrap();
        assert_eq!(last.len(), if fail == 3 { 3 } else { 2 });
        assert_eq!(last.iter().any(|r| r["target"] == "译Hi [who]!"), fail == 3);
    }
}
