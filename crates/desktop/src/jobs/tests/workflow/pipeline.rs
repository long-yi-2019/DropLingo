use super::*;
use droplingo_model::rules::Rule;
use std::sync::atomic::AtomicBool;

#[derive(Default)]
struct Checker {
    input: Mutex<Vec<String>>,
    reviews: Mutex<Vec<Value>>,
    fail_once: AtomicBool,
    blank_once: AtomicBool,
    conflict: AtomicBool,
}

impl Brain for Checker {
    fn translate(
        &self,
        items: &[Entry],
        _: &Value,
        _: &dyn Fn() -> bool,
    ) -> Result<Vec<String>, String> {
        self.input
            .lock()
            .unwrap()
            .extend(items.iter().map(|e| e.source.clone()));
        if self.blank_once.swap(false, SeqCst) {
            return Ok(vec![String::new(); items.len()]);
        }
        Ok(items
            .iter()
            .map(|e| {
                e.source
                    .replace("Welcome", "欢迎")
                    .replace("Hello", "你好")
                    .replace("Alice", "爱丽丝")
                    .replace("Spoiler", "故事")
            })
            .collect())
    }
    fn review(
        &self,
        _: &[Entry],
        ctx: &Value,
        draft: &[String],
        _: &dyn Fn() -> bool,
    ) -> Result<Vec<String>, String> {
        self.reviews.lock().unwrap().push(ctx.clone());
        if self.fail_once.swap(false, SeqCst) {
            return Err("临时故障".into());
        }
        Ok(draft
            .iter()
            .map(|s| {
                if self.conflict.load(SeqCst) {
                    s.replace("爱丽丝", "小王")
                } else {
                    format!("{}！", s)
                }
            })
            .collect())
    }
}

#[test]
fn paid_review_resumes_without_translating_or_exposing_partial_results() {
    let (p, w, j, mut o) = setup("quality");
    fs::write(p.script(), "label start:\n    \"Hello [name]\"\n").unwrap();
    j.scan(&p.0).unwrap();
    o.review = true;
    let m = Checker::default();
    m.fail_once.store(true, SeqCst);
    assert!(j.run_task(&w, &m, o.clone(), false, |_| {}).is_err());
    assert_eq!(j.tasks(&w).unwrap()[0].done, 0);
    assert!(!p.patch().exists());
    drop(j);
    let j = Jobs::default();
    j.scan(&p.0).unwrap();
    let done = j.run_task(&w, &m, o, true, |_| {}).unwrap();
    assert_eq!(m.input.lock().unwrap().len(), 1);
    assert!(m.reviews.lock().unwrap()[0]["issues"][0]["reason"]
        .as_str()
        .is_some_and(|s| !s.is_empty()));
    assert_eq!(done.corrected, 1);
    assert_eq!(done.stage, "complete");
}
#[test]
fn rules_allow_recovery_and_never_change_patch_keys() {
    let (p, w, j, mut o) = setup("expert");
    fs::write(p.script(), "label start:\n    \"Hello [name]\"\n").unwrap();
    j.scan(&p.0).unwrap();
    o.rules = vec![
        Rule {
            stage: "pre".into(),
            from: "Hello".into(),
            to: "Welcome".into(),
            enabled: true,
            ..Default::default()
        },
        Rule {
            stage: "post".into(),
            from: "欢迎".into(),
            to: "欢迎光临".into(),
            enabled: true,
            ..Default::default()
        },
    ];
    let m = Checker::default();
    let task = j.run_task(&w, &m, o.clone(), false, |_| {}).unwrap();
    assert_eq!(task.options.rules, o.rules);
    assert_eq!(m.input.lock().unwrap()[0], "Welcome [name]");
    let row = j
        .rows(&w, "", "corrected", "", 0, 10)
        .unwrap()
        .rows
        .remove(0);
    assert_eq!(row.original_target, "欢迎 [name]");
    assert_eq!(row.target, "欢迎光临 [name]");
    j.publish(&w).unwrap();
    assert!(fs::read_to_string(p.patch())
        .unwrap()
        .contains("Hello [name]"));
    let mut bad = o.clone();
    bad.rules[0].from.clear();
    assert!(j.save_options(&w, bad).is_err());
    j.edit_row(&w, 0, row.original_target, true).unwrap();
    assert_eq!(j.tasks(&w).unwrap()[0].corrected, 0);
}
#[test]
fn polish_resumes_only_pending_rows_and_skips_locks_and_approved_literals() {
    let (p, w, j, mut o) = setup("expert");
    o.polish = true;
    o.batch_size = 4;
    o.terms.push(crate::jobs::tasks::Term {
        source: "Spoiler 2".into(),
        target: "固定 2".into(),
        kind: "term".into(),
        ..Default::default()
    });
    j.prepare_expert(&w, o.clone(), Intent::Create).unwrap();
    j.edit_row(&w, 0, "保留 1".into(), true).unwrap();
    let m = Checker::default();
    let e = j
        .run_task(&w, &m, o.clone(), true, |pr| {
            if pr.stage == "polish" && pr.pipeline_done > 0 {
                j.pause().unwrap()
            }
        })
        .unwrap_err();
    assert!(e.contains("暂停"));
    let st = j.tasks(&w).unwrap().pop().unwrap();
    assert_eq!(st.done, st.total);
    assert_eq!(st.stage, "polish");
    assert_eq!(
        j.save_options(&w, o.clone()).unwrap().stage_done,
        st.stage_done
    );
    assert!(st.stage_done > 0);
    assert!(j.publish(&w).is_err());
    assert!(!p.patch().exists());
    drop(j);
    let j = Jobs::default();
    j.scan(&p.0).unwrap();
    let result = j.run_task(&w, &m, o.clone(), true, |_| {}).unwrap();
    assert_eq!(result.stage, "complete");
    assert_eq!(m.input.lock().unwrap().len(), 23);
    let page = j.rows(&w, "", "all", "", 0, 30).unwrap();
    assert_eq!(page.rows[0].target, "保留 1");
    assert_eq!(page.rows[1].target, "固定 2");
    for r in &page.rows[2..] {
        assert_eq!(r.target.matches('！').count(), 1);
        assert_eq!(r.target, format!("{}！", r.original_target));
    }
    assert!(m
        .reviews
        .lock()
        .unwrap()
        .iter()
        .all(|c| c["polish"] == true));
    let calls = m.reviews.lock().unwrap().len();
    j.run_task(&w, &m, o, true, |_| {}).unwrap();
    assert_eq!(calls, m.reviews.lock().unwrap().len());
    j.publish(&w).unwrap();
}

#[test]
fn retry_blank_only_once_and_prevent_new_name_conflict_during_polish() {
    let (p, w, j, mut o) = setup("quality");
    fs::write(p.script(), "label start:\n    \"Hello Alice\"\n").unwrap();
    j.scan(&p.0).unwrap();
    o.polish = true;
    o.terms.push(crate::jobs::tasks::Term {
        source: "Alice".into(),
        target: "爱丽丝".into(),
        kind: "character".into(),
        ..Default::default()
    });
    let m = Checker::default();
    m.blank_once.store(true, SeqCst);
    m.conflict.store(true, SeqCst);
    let t = j.run_task(&w, &m, o, false, |_| {}).unwrap();
    assert_eq!(m.input.lock().unwrap().len(), 2);
    assert_eq!(t.corrected, 0);
    assert!(fs::read_to_string(p.patch()).unwrap().contains("爱丽丝"));
}

#[test]
fn fast_scans_without_paid_analysis_and_checks_character_names_globally() {
    let (p, w, j, o) = setup("fast");
    fs::write(
        p.script(),
        "define a = Character(\"Alice\")\nlabel start:\n    a \"Hello Alice\"\n",
    )
    .unwrap();
    let info = serde_json::to_value(j.scan(&p.0).unwrap()).unwrap();
    assert!(info["candidateCount"].as_u64().unwrap() > 0);
    assert_eq!(info["analysisCalls"], 1);
    let m = Fake::default();
    let mut stages = Vec::new();
    let done = j
        .run_task(&w, &m, o, false, |pr| stages.push(pr.stage))
        .unwrap();
    assert!(stages.contains(&"consistency"));
    assert_eq!(m.reviews.load(SeqCst), 0);
    assert!(done.installed);
}

#[test]
fn lifecycle_does_not_reapply_user_rules_to_corrected_text() {
    let (p, w, j, mut o) = setup("expert");
    fs::write(p.script(), "label start:\n    \"Welcome [name]\"\n").unwrap();
    j.scan(&p.0).unwrap();
    o.review = true;
    o.polish = true;
    o.rules.push(Rule {
        stage: "post".into(),
        from: "欢迎".into(),
        to: "欢迎光临".into(),
        enabled: true,
        ..Default::default()
    });
    j.run_task(&w, &Checker::default(), o, false, |_| {})
        .unwrap();
    let row = j.rows(&w, "", "all", "", 0, 1).unwrap().rows.remove(0);
    assert_eq!(row.target.matches("光临").count(), 1);
}
