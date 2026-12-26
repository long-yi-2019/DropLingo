use super::*;
use droplingo_model::OpenAiTranslator;
use std::time::Duration;

#[test]
fn expanding_last_pre_rule_is_detected_before_first_request() {
    let (p, w, j, mut o) = setup("expert");
    fs::write(p.script(), "label start:\n    \"Hello\"\n    \"xxxxxxx\"\n").unwrap();
    j.scan(&p.0).unwrap();
    o.budget = 1024;
    o.batch_size = 1;
    o.rules = vec![droplingo_model::rules::Rule {
        enabled: true,
        stage: "pre".into(),
        from: "x".into(),
        to: "替".repeat(200),
        ..Default::default()
    }];
    let model = Fake::default();
    let result = j.run_task(&w, &model, o, false, |_| {});
    assert!(matches!(result,Err(ref s) if s.contains("预算")));
    assert!(model.batches.lock().unwrap().is_empty());
}

#[test]
#[cfg(windows)]
fn disk_check_rejects_impossible_allocation_without_writing() {
    let p = Project::new();
    assert!(Game::check_space(&p.0, u64::MAX)
        .unwrap_err()
        .contains("空间不足"));
    assert!(!p.stage().exists());
}

#[test]
fn preflight_reports_unique_counts_and_bills_by_real_branch_batches() {
    let (p, _, j, _) = setup("fast");
    fs::write(
        p.script(),
        "label a:\n    \"Hello\"\n    \"Hello\"\n    \"Goodbye\"\n",
    )
    .unwrap();
    let info = j.scan(&p.0).unwrap();
    let r = serde_json::to_value(info.compatibility).unwrap();
    assert_eq!(r["occurrences"], 3);
    assert_eq!(r["unique"], 2);
    assert_eq!(r["estimates"]["fast"]["requests"], 1);
    assert!(r["estimates"]["quality"]["requests"].as_u64().unwrap() >= 2);
    for mode in ["quality", "fast", "expert"] {
        let row = &r["estimates"][mode];
        assert!(row["seconds"].as_u64().unwrap() > 0);
        assert!(row["output"].as_u64().unwrap() > 0);
        assert_eq!(
            row["tokens"],
            row["input"].as_u64().unwrap() + row["output"].as_u64().unwrap()
        );
        assert_eq!(row["problem"], "");
    }
    fs::write(
        p.script(),
        "label a:\n    \"Hello\"\nlabel b:\n    \"Goodbye\"\n",
    )
    .unwrap();
    let info = serde_json::to_value(j.scan(&p.0).unwrap()).unwrap();
    assert_eq!(info["compatibility"]["estimates"]["fast"]["requests"], 2);
    assert!(!p.patch().exists() && !p.stage().exists());
}
#[test]
fn malformed_last_row_never_sends_a_valid_first_batch() {
    let (p, w, j, mut o) = setup("fast");
    fs::write(
        p.script(),
        "label a:\n    \"First line.\"\n    \"Broken [name\"\n",
    )
    .unwrap();
    let scan = j.scan(&p.0).unwrap();
    let model = Fake::default();
    o.batch_size = 1;
    assert!(j.run_task(&w, &model, o, false, |_| {}).is_err());
    assert!(model.batches.lock().unwrap().is_empty());
    assert_eq!(scan.compatibility.level, "blocked");
    assert!(scan
        .compatibility
        .checks
        .iter()
        .any(|x| x.detail.contains("script.rpy") && x.detail.contains('3')));
    assert!(!p.patch().exists());
}
#[test]
fn oversized_text_blocks_paid_analysis_but_expert_can_increase_budget() {
    let (p, w, j, mut o) = setup("expert");
    let long = "行".repeat(3600);
    fs::write(p.script(), format!("label a:\n    \"{long}\"\n")).unwrap();
    let scan = serde_json::to_value(j.scan(&p.0).unwrap()).unwrap();
    let service = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    service.set_nonblocking(true).unwrap();
    let model = OpenAiTranslator::new(
        &format!("http://{}", service.local_addr().unwrap()),
        "fixture",
        "",
        Duration::from_millis(80),
    )
    .unwrap();
    let e = j.analyze(&model).err().unwrap();
    assert!(service.accept().is_err(), "{e}");
    assert!(e.contains("预算"), "{e}");
    assert!(scan["compatibility"]["estimates"]["quality"]["problem"]
        .as_str()
        .unwrap()
        .contains("预算"));
    o.budget = 16384;
    let edited = j.run_task(&w, &Fake::default(), o, false, |_| {}).unwrap();
    assert_eq!(edited.done, 1);
}
#[test]
fn expert_selected_retry_checks_write_conflicts_before_the_model() {
    let (p, w, j, o) = setup("expert");
    j.prepare_expert(&w, o.clone(), Intent::Create).unwrap();
    fs::write(p.stage(), "external").unwrap();
    let model = Fake::default();
    assert!(j.retranslate(&w, &model, &[0], o).is_err());
    assert!(model.batches.lock().unwrap().is_empty());
    assert_eq!(fs::read_to_string(p.stage()).unwrap(), "external");
}
#[test]
fn default_module_excludes_exact_key_in_tasks_and_rechecks_changes() {
    let (p, w, j, o) = setup("fast");
    let folder = p.0.join("game/tl/None");
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join("common.rpym");
    let table = "translate None strings:\n    old \"Spoiler 1\"\n    new \"已有译文\"\n";
    fs::write(&file, table).unwrap();
    let info = j.scan(&p.0).unwrap();
    assert_eq!(info.count, 24);
    let r = serde_json::to_value(info.compatibility).unwrap();
    assert_eq!(r["unique"], 25);
    assert_eq!(r["occurrences"], 26);
    assert_eq!(r["excluded"], serde_json::json!(["Spoiler 1"]));
    let model = Fake::default();
    j.run_task(&w, &model, o.clone(), false, |_| {}).unwrap();
    assert!(!model
        .batches
        .lock()
        .unwrap()
        .iter()
        .flatten()
        .any(|s| s == "Spoiler 1"));
    assert!(!Game::open(&p.0)
        .unwrap()
        .read_patch()
        .unwrap()
        .translations
        .contains_key("Spoiler 1"));
    assert_eq!(fs::read_to_string(&file).unwrap(), table);
    let previous = fs::read(p.patch()).unwrap();
    fs::write(&file, table.replace("Spoiler 1", "Spoiler 2")).unwrap();
    let changed = Fake::default();
    assert!(j.run_task(&w, &changed, o, false, |_| {}).is_err());
    assert!(changed.batches.lock().unwrap().is_empty());
    assert_eq!(fs::read(p.patch()).unwrap(), previous);
}
