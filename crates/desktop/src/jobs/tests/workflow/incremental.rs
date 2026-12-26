use super::*;

#[test]
fn rebuilding_after_insert_keeps_edited_and_locked_lines_by_source() {
    let (p, w, j, o) = setup("expert");
    j.prepare_expert(&w, o.clone(), Intent::Create).unwrap();
    j.edit_row(&w, 1, "我的译文 2".into(), false).unwrap();
    j.edit_row(&w, 2, "固定 3".into(), true).unwrap();
    let src = fs::read_to_string(p.script())
        .unwrap()
        .replace("label start:", "label start:\n    \"New prologue\"");
    fs::write(p.script(), src).unwrap();
    j.scan(&p.0).unwrap();
    let rebuilt = j.prepare_expert(&w, o, Intent::Replace).unwrap();
    assert_eq!(
        rebuilt.done, 2,
        "changed scan must preserve manual translations even without an explicit import"
    );
    let all = j.rows(&w, "", "all", "", 0, 10).unwrap();
    assert_eq!(all.rows[2].target, "我的译文 2");
    assert!(!all.rows[2].locked);
    assert_eq!(all.rows[3].target, "固定 3");
    assert!(all.rows[3].locked);
}

#[test]
fn shares_safe_interface_strings_but_never_auto_shares_dialogue() {
    let (p, w, j, o) = setup("fast");
    let next = Project::new();
    for game in [&p, &next] {
        fs::write(game.script(), "screen menu_test():\n    textbutton \"Save\" action Return()\nlabel start:\n    \"Spoiler 1\"\n").unwrap();
    }
    let model = Fake::default();
    j.scan(&p.0).unwrap();
    j.run_task(&w, &model, o.clone(), false, |_| {}).unwrap();
    j.scan(&next.0).unwrap();
    model.batches.lock().unwrap().clear();
    let task = j.run_task(&w, &model, o, false, |_| {}).unwrap();
    assert_eq!(task.total, 2);
    assert_eq!(task.reused, 1);
    assert_eq!(
        model
            .batches
            .lock()
            .unwrap()
            .iter()
            .flatten()
            .collect::<Vec<_>>(),
        ["Spoiler 1"]
    );
}

fn selected_source(j: &Jobs, w: &Workspace, mode: &str) -> String {
    j.memory_sources(w, mode)
        .unwrap()
        .into_iter()
        .find(|r| r.current && !r.history)
        .unwrap()
        .id
}

#[test]
fn dynamic_flow_rescan_sends_one_new_key_and_preserves_old_work_in_all_modes() {
    // Keep the same visible lines on both scans. Only the newly traceable
    // origins change, including one key also used in ordinary dialogue.
    let old = r#"label start:
    "Spoiler returns."
    "Spoiler before the bridge."
screen journal():
    $ body = load_body()
    $ hint = load_hint()
    $ title = load_title()
    $ unused = "Spoiler private."
    text "[body!t]"
    text hint
    text title
"#;
    let updated = old
        .replace("load_body()", "\"Spoiler at the coast.\"")
        .replace("load_hint()", "\"Spoiler at the coast.\"")
        .replace("load_title()", "\"Spoiler returns.\"");
    for mode in ["fast", "quality", "expert"] {
        let (p, w, j, mut o) = setup(mode);
        o.review = mode != "fast";
        o.polish = mode != "fast";
        let model = Fake::default();
        fs::write(p.script(), old).unwrap();
        j.scan(&p.0).unwrap();
        let prior = j.run_task(&w, &model, o, false, |_| {}).unwrap();
        if mode == "expert" {
            j.edit_row(&w, 0, "手动锁定".into(), true).unwrap();
            j.publish(&w).unwrap();
        }
        let id = selected_source(&j, &w, mode);
        drop(j);
        fs::write(p.script(), &updated).unwrap();
        let j = Jobs::default();
        j.scan(&p.0).unwrap();
        let import = |id: &str, reused: usize, added: usize| {
            let preview = serde_json::to_value(j.memory_preview(&w, mode, id).unwrap()).unwrap();
            assert_eq!(preview["added"], added, "{mode}: {preview}");
            assert_eq!(preview["reusable"], reused, "{mode}: {preview}");
            let options: Options = serde_json::from_value(preview["options"].clone()).unwrap();
            model.batches.lock().unwrap().clear();
            model.reviews.store(0, SeqCst);
            if mode == "expert" {
                j.prepare_expert(&w, options.clone(), Intent::Replace)
                    .unwrap();
            }
            let task = j
                .run_task(&w, &model, options, mode == "expert", |_| {})
                .unwrap();
            assert_eq!((task.done, task.reused), (reused + added, reused), "{mode}");
        };
        import(&id, prior.done, 1);
        assert_eq!(
            model
                .batches
                .lock()
                .unwrap()
                .iter()
                .flatten()
                .collect::<Vec<_>>(),
            ["Spoiler at the coast."],
            "{mode}"
        );
        if mode == "expert" {
            let first = j.rows(&w, "", "all", "", 0, 1).unwrap().rows.remove(0);
            assert!(first.locked);
            assert_eq!(first.target, "手动锁定");
            j.publish(&w).unwrap();
        }
        let patch = Game::open(&p.0).unwrap().read_patch().unwrap();
        assert_eq!(
            patch.translations["Spoiler at the coast."],
            "剧情 at the coast."
        );
        assert!(!patch.translations.contains_key("Spoiler private."));
        j.scan(&p.0).unwrap();
        import(&selected_source(&j, &w, mode), prior.done + 1, 0);
        assert!(model.batches.lock().unwrap().is_empty(), "{mode}");
        assert_eq!(model.reviews.load(SeqCst), 0, "{mode}");
    }
}

#[test]
fn linked_incremental_sends_only_new_changes_and_their_context_breaks() {
    let (p, w, j, mut o) = setup("quality");
    o.polish = true;
    let m = Fake::default();
    let script="label start:\n    \"Spoiler A\"\n    \"Spoiler B\"\n    \"Spoiler C\"\nlabel tail:\n    \"Spoiler D\"\n";
    fs::write(p.script(), script).unwrap();
    j.scan(&p.0).unwrap();
    j.run_task(&w, &m, o.clone(), false, |_| {}).unwrap();
    o.memory_source = selected_source(&j, &w, "quality");
    let next = Project::new();
    fs::write(
        next.script(),
        script.replace("Spoiler B", "Spoiler B revised") + "    \"Spoiler E\"\n",
    )
    .unwrap();
    j.scan(&next.0).unwrap();
    m.batches.lock().unwrap().clear();
    let r = j.run_task(&w, &m, o, false, |_| {}).unwrap();
    let sent = m.batches.lock().unwrap();
    assert_eq!(
        sent.iter().flatten().collect::<Vec<_>>(),
        ["Spoiler B revised", "Spoiler C", "Spoiler E"]
    );
    assert_eq!((r.done, r.reused, r.installed), (5, 2, true));
}

#[test]
fn repeated_story_with_polish_reuses_everything_even_when_batches_change() {
    let (_p, w, j, mut o) = setup("quality");
    o.review = true;
    o.polish = true;
    let m = Fake::default();
    j.run_task(&w, &m, o.clone(), false, |_| {}).unwrap();
    o.memory_source = selected_source(&j, &w, "quality");
    o.batch_size = 3;
    let next = Project::new();
    j.scan(&next.0).unwrap();
    m.batches.lock().unwrap().clear();
    m.reviews.store(0, SeqCst);
    let r = j.run_task(&w, &m, o, false, |_| {}).unwrap();
    assert_eq!(r.reused, 25);
    assert!(m.batches.lock().unwrap().is_empty());
    assert_eq!(m.reviews.load(SeqCst), 0);
}

#[test]
fn missing_import_must_fail_before_draft_replacement_or_billing() {
    let (_p, w, j, mut o) = setup("fast");
    let m = Fake::default();
    o.memory_source = "../other".into();
    assert!(j.run_task(&w, &m, o, false, |_| {}).is_err());
    assert!(m.batches.lock().unwrap().is_empty());
    assert!(j.tasks(&w).unwrap().is_empty());
}

#[test]
fn preview_counts_do_not_move_deleted_text_or_trust_stale_suggestions() {
    let (p, w, j, o) = setup("fast");
    let first="label start:\n    \"A quiet night\"\n    \"Close my window\"\n    \"Goodbye\"\nlabel old:\n    \"Old chapter\"\n";
    fs::write(p.script(), first).unwrap();
    j.scan(&p.0).unwrap();
    let m = Fake::default();
    j.run_task(&w, &m, o, false, |_| {}).unwrap();
    let id = selected_source(&j, &w, "fast");
    fs::write(
        p.script(),
        first
            .replace("Close my window", "Close my window please")
            .replace(
                "label old:\n    \"Old chapter\"",
                "label next:\n    \"The sea\"",
            ),
    )
    .unwrap();
    j.scan(&p.0).unwrap();
    let preview = serde_json::to_value(j.memory_preview(&w, "fast", &id).unwrap()).unwrap();
    for k in ["review", "added", "removed", "modified", "reusable"] {
        assert_eq!(preview[k], 1, "{k}: {preview}");
    }
    let prefs: Options = serde_json::from_value(preview["options"].clone()).unwrap();
    assert_eq!(prefs.memory_source, id);
    j.run_task(&w, &m, prefs.clone(), false, |_| {}).unwrap();
    assert!(!fs::read_to_string(p.patch())
        .unwrap()
        .contains("Old chapter"));
    m.batches.lock().unwrap().clear();
    assert!(j.run_task(&w, &m, prefs, false, |_| {}).is_err());
    assert!(m.batches.lock().unwrap().is_empty());
    let history = j
        .memory_sources(&w, "fast")
        .unwrap()
        .into_iter()
        .find(|r| r.history)
        .unwrap();
    j.forget_memory(&w, "fast", &history.id).unwrap();
    assert!(j.memory_preview(&w, "fast", &history.id).is_err());
    assert!(j.tasks(&w).unwrap()[0].installed);
}

#[test]
fn same_text_with_a_changed_speaker_or_another_route_needs_review() {
    let (p, w, j, o) = setup("quality");
    let script="label start:\n    a \"Hello\"\n    menu:\n        \"Leave\":\n            \"Turn the key\"\n        \"Stay\":\n            \"Rest here\"\n";
    fs::write(p.script(), script).unwrap();
    j.scan(&p.0).unwrap();
    j.run_task(&w, &Fake::default(), o, false, |_| {}).unwrap();
    let id = selected_source(&j, &w, "quality");
    fs::write(
        p.script(),
        script
            .replace("a \"Hello\"", "b \"Hello\"")
            .replace("Turn the key", "TEMP")
            .replace("Rest here", "Turn the key")
            .replace("TEMP", "Rest here"),
    )
    .unwrap();
    j.scan(&p.0).unwrap();
    let preview = serde_json::to_value(j.memory_preview(&w, "quality", &id).unwrap()).unwrap();
    assert_eq!(preview["review"], 5);
    assert_eq!(preview["reusable"], 0);
}

#[test]
fn expert_hints_survive_restart_and_do_not_translate_fuzzy_matches_locally() {
    let (p, w, j, mut o) = setup("expert");
    let script = "label start:\n    \"Spoiler by the castle.\"\n";
    fs::write(p.script(), script).unwrap();
    j.scan(&p.0).unwrap();
    let m = Fake::default();
    j.run_task(&w, &m, o.clone(), false, |_| {}).unwrap();
    o.memory_source = selected_source(&j, &w, "expert");
    o.references = true;
    fs::write(p.script(), script.replace("castle.", "castle again.")).unwrap();
    j.scan(&p.0).unwrap();
    assert_eq!(
        j.prepare_expert(&w, o.clone(), Intent::Replace)
            .unwrap()
            .done,
        0
    );
    drop(j);
    let j = Jobs::default();
    j.scan(&p.0).unwrap();
    let db = crate::store::Store::open(&p.0.join("user"), &p.0.join("game"), "expert").unwrap();
    assert_eq!(
        db.references().unwrap().get(&0),
        Some(&(
            "Spoiler by the castle.".into(),
            "剧情 by the castle.".into()
        ))
    );
    m.batches.lock().unwrap().clear();
    let r = j.run_task(&w, &m, o, true, |_| {}).unwrap();
    assert_eq!((r.reused, r.done), (0, 1));
    assert_eq!(m.batches.lock().unwrap().len(), 1);
}

#[test]
fn ui_reuse_can_be_disabled_and_cannot_override_project_glossary() {
    let (p, w, j, mut o) = setup("fast");
    let script = "screen title():\n    textbutton \"Save\" action Return()\n";
    fs::write(p.script(), script).unwrap();
    j.scan(&p.0).unwrap();
    let fake = Fake::default();
    j.run_task(&w, &fake, o.clone(), false, |_| {}).unwrap();
    let second = Project::new();
    fs::write(second.script(), script).unwrap();
    j.scan(&second.0).unwrap();
    o.shared_ui = false;
    assert_eq!(
        j.run_task(&w, &fake, o.clone(), false, |_| {})
            .unwrap()
            .reused,
        0
    );
    o.shared_ui = true;
    o.terms.push(crate::jobs::tasks::Term {
        source: "Save".into(),
        kind: "term".into(),
        target: "写入存档".into(),
        ..Default::default()
    });
    j.run_task(&w, &fake, o, false, |_| {}).unwrap();
    assert!(fs::read_to_string(second.patch())
        .unwrap()
        .contains("写入存档"));
}

#[test]
fn only_exact_legacy_game_can_backfill_context_on_open() {
    let (p, w, j, o) = setup("quality");
    j.run_task(&w, &Fake::default(), o, false, |_| {}).unwrap();
    let db = workspace_db(&p);
    db.execute("UPDATE entries SET stamp=''", []).unwrap();
    db.execute(
        "UPDATE tasks SET options=json_set(options,'$.promptVersion','0.6.1') WHERE mode='quality'",
        [],
    )
    .unwrap();
    let src = fs::read_to_string(p.script()).unwrap();
    fs::write(p.script(), src.clone() + "    \"Another line\"\n").unwrap();
    j.scan(&p.0).unwrap();
    let n = || {
        db.query_row("SELECT count(*) FROM entries WHERE stamp<>''", [], |row| {
            row.get::<_, usize>(0)
        })
        .unwrap()
    };
    assert!(!j.tasks(&w).unwrap()[0].source_matches);
    assert_eq!(n(), 0);
    fs::write(p.script(), src).unwrap();
    j.scan(&p.0).unwrap();
    assert!(!j.tasks(&w).unwrap()[0].prompt_matches);
    assert_eq!(n(), 25);
}

#[test]
#[ignore = "Use DROPLINGO_STRESS=300000 for the larger scan"]
fn incremental_long_game_appends_once_and_publishes() {
    use std::{fmt::Write, time::Instant};
    let n = if std::env::var("DROPLINGO_STRESS").as_deref() == Ok("300000") {
        300000
    } else {
        100000
    };
    let (p, w, j, mut o) = setup("fast");
    let mut game = String::new();
    for i in 0..n {
        if i % 500 == 0 {
            writeln!(game, "label block_{i}:").unwrap();
        }
        writeln!(game, "    \"Spoiler {i} [guest].\"").unwrap();
    }
    o.batch_size = 24;
    let start = Instant::now();
    fs::write(p.script(), &game).unwrap();
    j.scan(&p.0).unwrap();
    let fake = Fake::default();
    j.run_task(&w, &fake, o, false, |_| {}).unwrap();
    let first = start.elapsed();
    fake.batches.lock().unwrap().clear();
    let added = 100;
    writeln!(game, "label new_scene:").unwrap();
    for i in n..n + added {
        writeln!(game, "    \"Spoiler {i} [guest].\"").unwrap();
    }
    fs::write(p.script(), game).unwrap();
    let t = Instant::now();
    j.scan(&p.0).unwrap();
    let id = selected_source(&j, &w, "fast");
    let preview = serde_json::to_value(j.memory_preview(&w, "fast", &id).unwrap()).unwrap();
    assert_eq!(preview["reusable"], n);
    assert_eq!(preview["added"], added);
    let peek = t.elapsed();
    let opts: Options = serde_json::from_value(preview["options"].clone()).unwrap();
    let started = Instant::now();
    let result = j.run_task(&w, &fake, opts, false, |_| {}).unwrap();
    let elapsed = started.elapsed();
    assert_eq!(
        (result.done, result.reused, result.installed),
        (n + added, n, true)
    );
    let batches = fake.batches.lock().unwrap();
    assert_eq!(batches.iter().flatten().count(), added);
    assert_eq!(
        fs::read_to_string(p.patch())
            .unwrap()
            .matches("    old ")
            .count(),
        n + added
    );
    println!(
        "INPUT={n} baseline={first:?} preview={peek:?} update={elapsed:?} sent={added} calls={}",
        batches.len()
    );
    j.uninstall().unwrap();
}

#[test]
fn can_never_skip_unfinished_polish_by_moving_the_game() {
    let (_p, w, j, mut o) = setup("quality");
    o.polish = true;
    let model = Fake::default();
    let reason = j
        .run_task(&w, &model, o.clone(), false, |p| {
            if p.stage == "polish" && p.pipeline_done == 0 {
                j.pause().unwrap();
            }
        })
        .unwrap_err();
    assert!(reason.contains("暂停"));
    let prior = selected_source(&j, &w, "quality");
    let next = Project::new();
    j.scan(&next.0).unwrap();
    o.memory_source = prior;
    model.reviews.store(0, SeqCst);
    let status = j.run_task(&w, &model, o, false, |_| {}).unwrap();
    assert_eq!(status.stage, "complete");
    assert!(model.reviews.load(SeqCst) > 0);
}

#[test]
fn inherited_manual_review_reasons_survive_direct_publish_and_glossary_changes() {
    let (p, w, j, o) = setup("expert");
    fs::write(p.script(), "label start:\n    a \"Spoiler 1\"\n").unwrap();
    j.scan(&p.0).unwrap();
    j.prepare_expert(&w, o.clone(), Intent::Create).unwrap();
    j.edit_row(&w, 0, "Spoiler 1".into(), true).unwrap();
    let mut o = o;
    o.memory_source = selected_source(&j, &w, "expert");
    let other = Project::new();
    fs::write(other.script(), "label start:\n    b \"Spoiler 1\"\n").unwrap();
    j.scan(&other.0).unwrap();
    let task = j.prepare_expert(&w, o.clone(), Intent::Create).unwrap();
    assert_eq!(task.flagged, 1);
    let issues = || {
        j.rows(&w, "", "all", "", 0, 1)
            .unwrap()
            .rows
            .remove(0)
            .issue
    };
    assert!(issues().contains("译文与原文相同"));
    assert!(issues().contains("语境"));
    o.terms.push(crate::jobs::tasks::Term {
        kind: "term".into(),
        source: "Spoiler".into(),
        target: "剧情".into(),
        ..Default::default()
    });
    j.save_options(&w, o).unwrap();
    assert!(issues().contains("语境"));
    assert!(issues().contains("术语"));
    j.publish(&w).unwrap();
}

#[test]
fn manual_context_warning_survives_current_and_archived_imports_until_reviewed() {
    let (p, w, j, mut o) = setup("expert");
    let first = "label start:\n    a \"Hello\"\n";
    fs::write(p.script(), first).unwrap();
    j.scan(&p.0).unwrap();
    j.prepare_expert(&w, o.clone(), Intent::Create).unwrap();
    j.edit_row(&w, 0, "你好".into(), false).unwrap();

    let second = first.replace("a \"Hello\"", "b \"Hello\"");
    fs::write(p.script(), &second).unwrap();
    j.scan(&p.0).unwrap();
    let rebuild = || j.prepare_expert(&w, o.clone(), Intent::Replace).unwrap();
    assert_eq!(rebuild().flagged, 1);
    fs::write(p.script(), format!("{second}label extra:\n    \"New\"\n")).unwrap();
    j.scan(&p.0).unwrap();
    let current = rebuild();
    let archive = j
        .memory_sources(&w, "expert")
        .unwrap()
        .into_iter()
        .find(|s| s.history)
        .unwrap();
    let next = Project::new();
    fs::write(next.script(), &second).unwrap();
    j.scan(&next.0).unwrap();
    o.memory_source = archive.id;
    let imported = j.prepare_expert(&w, o.clone(), Intent::Create).unwrap();
    assert_eq!((current.flagged, imported.flagged), (1, 1));
    let issue = j
        .rows(&w, "", "all", "", 0, 1)
        .unwrap()
        .rows
        .remove(0)
        .issue;
    assert!(issue.contains("语境"));

    // An explicit human correction acknowledges the changed context.
    assert_eq!(j.edit_row(&w, 0, "您好".into(), false).unwrap().flagged, 0);
    o.memory_source.clear();
    assert_eq!(j.prepare_expert(&w, o, Intent::Replace).unwrap().flagged, 0);
}
