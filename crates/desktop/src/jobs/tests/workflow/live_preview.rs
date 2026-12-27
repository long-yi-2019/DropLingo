use super::*;
use serde_json::json;

#[test]
fn live_preview_defaults_to_no_content() {
    let (_p, w, jobs, options) = setup("fast");
    jobs.run_task(&w, &Fake::default(), options, false, |p| {
        let event = serde_json::to_value(p).unwrap();
        assert!(event.get("preview").is_none());
        assert!(!event.to_string().contains("Spoiler"));
    })
    .unwrap();
}

#[test]
fn live_preview_reports_recent_saved_pairs_instead_of_unfinished_text() {
    let (p, w, jobs, options) = setup("fast");
    let mut first = None;
    let mut last = None;
    jobs.run_with_preview(&w, &Fake::default(), options, false, true, |p| {
        let event = serde_json::to_value(&p).unwrap();
        if p.done == 0 {
            assert!(event.get("preview").is_none());
        }
        if let Some(lines) = event.get("preview").and_then(Value::as_array) {
            if first.is_none() {
                assert!(p.done > 0);
                assert!(!p.checking);
                first = Some(lines[0].clone());
            }
            last = Some(lines.clone());
        }
    })
    .unwrap();
    assert_eq!(
        first,
        Some(json!({"id":0,"speaker":null,"source":"Spoiler 1","target":"剧情 1"}))
    );
    let last = last.unwrap();
    assert_eq!(last.len(), 8);
    assert_eq!(last[0]["id"], 17);
    assert_eq!(last[7]["target"], "剧情 25");
    let patch = Game::open(&p.0).unwrap().read_patch().unwrap();
    assert_eq!(patch.translations["Spoiler 25"], "剧情 25");
}

#[test]
fn live_preview_switch_discards_history_and_does_not_invalidate_resume() {
    let (_p, w, jobs, mut options) = setup("fast");
    options.batch_size = 6;
    let model = Fake::default();
    assert!(jobs.set_preview(true).is_err());
    let mut seen = Vec::new();
    let paused = jobs
        .run_with_preview(&w, &model, options.clone(), false, true, |p| {
            if p.stage == "translating" && p.done > 0 {
                let event = serde_json::to_value(&p).unwrap();
                if let Some(rows) = event["preview"].as_array() {
                    seen.push((p.done, rows[0]["id"].as_u64().unwrap()));
                }
                match p.done {
                    6 => jobs.set_preview(false).unwrap(),
                    12 => jobs.set_preview(true).unwrap(),
                    18 => jobs.pause().unwrap(),
                    _ => {}
                }
            }
        })
        .unwrap_err();
    assert_eq!(paused, "已暂停汉化。");
    assert_eq!(seen, [(6, 0), (18, 12)]);
    assert!(jobs.set_preview(true).is_err());
    let task = jobs
        .run_task(&w, &model, options, true, |p| {
            assert!(serde_json::to_value(p).unwrap().get("preview").is_none());
        })
        .unwrap();
    assert_eq!(task.done, 25);
    assert!(jobs.set_preview(true).is_err());
}

#[test]
fn live_preview_limits_unicode_without_changing_the_saved_translation() {
    let (p, w, jobs, options) = setup("fast");
    let suffix = "界".repeat(1024);
    let source = format!("Spoiler {suffix}");
    fs::write(p.script(), format!("label start:\n    nina \"{source}\"\n")).unwrap();
    jobs.scan(&p.0).unwrap();
    let mut line = None;
    jobs.run_with_preview(&w, &Fake::default(), options, false, true, |p| {
        let event = serde_json::to_value(p).unwrap();
        if let Some(lines) = event["preview"].as_array() {
            line = Some(lines[0].clone());
        }
    })
    .unwrap();
    let row = line.unwrap();
    assert_eq!(row["speaker"], "nina");
    for field in ["source", "target"] {
        let content = row[field].as_str().unwrap();
        assert!(content.ends_with('…') && content.chars().count() <= 401);
    }
    let patch = Game::open(&p.0).unwrap().read_patch().unwrap();
    assert_eq!(patch.translations[&source], format!("剧情 {suffix}"));
}

#[test]
fn live_preview_works_in_calibration_and_only_after_sqlite_commit() {
    let (project, w, jobs, options) = setup("fast");
    let limits = crate::jobs::tasks::Calibration {
        batches: 1,
        requests: 8,
        tokens: 20000,
    };
    let mut count = 0;
    jobs.calibrate_with_preview(&w, &Fake::default(), options, limits, true, |p| {
        let event = serde_json::to_value(p).unwrap();
        if let Some(lines) = event["preview"].as_array() {
            let db = workspace_db(&project);
            for row in lines {
                let stored: String = db
                    .query_row(
                        "SELECT target FROM entries WHERE mode='fast' AND id=?1",
                        [row["id"].as_i64().unwrap()],
                        |r| r.get(0),
                    )
                    .unwrap();
                assert_eq!(row["target"], stored);
                count += 1;
            }
        }
    })
    .unwrap();
    assert!(count > 0);
    assert!(!project.patch().exists());
}

struct Revision;
impl Brain for Revision {
    fn translate(
        &self,
        batch: &[Entry],
        _: &Value,
        _: &dyn Fn() -> bool,
    ) -> Result<Vec<String>, String> {
        Ok(batch
            .iter()
            .map(|e| e.source.replace("Spoiler", "剧情"))
            .collect())
    }
    fn review(
        &self,
        _: &[Entry],
        _: &Value,
        draft: &[String],
        _: &dyn Fn() -> bool,
    ) -> Result<Vec<String>, String> {
        Ok(draft.iter().map(|r| r.replace("剧情", "台词")).collect())
    }
}

#[test]
fn live_preview_polish_replaces_same_id_without_duplicate_rows() {
    let (project, w, jobs, mut options) = setup("quality");
    options.polish = true;
    options.review = false;
    fs::write(
        project.script(),
        "label start:\n    \"Spoiler one\"\n    \"Spoiler two\"\n",
    )
    .unwrap();
    jobs.scan(&project.0).unwrap();
    let mut events = Vec::new();
    jobs.run_with_preview(&w, &Revision, options, false, true, |p| {
        let event = serde_json::to_value(&p).unwrap();
        if let Some(lines) = event.get("preview").and_then(Value::as_array) {
            assert_eq!(lines.len(), 2);
            assert_eq!(lines[0]["id"], 0);
            assert_eq!(lines[1]["id"], 1);
            events.push(lines[1]["target"].clone());
        }
    })
    .unwrap();
    events.dedup();
    assert_eq!(events, [json!("剧情 two"), json!("台词 two")]);
}
