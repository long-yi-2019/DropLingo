use super::*;
use crate::jobs::tasks::patches::ExportOptions;
use droplingo_core::fonts::FontSettings;

fn export(format: &str) -> ExportOptions {
    ExportOptions {
        author: "民间译者".into(),
        patch_version: "1.1".into(),
        format: format.into(),
        terms: Vec::new(),
    }
}

#[test]
fn swapping_fonts_keeps_text_and_rolls_between_the_last_three_revisions() {
    let (p, w, j, o) = setup("fast");
    let mut fonts = FontSettings::uniform("original");
    fonts.name.scale = 108;
    j.apply_fonts(&w, fonts.clone()).unwrap();
    assert!(!p.patch().exists());
    j.run_task(&w, &Fake::default(), o, false, |_| {}).unwrap();
    let read = || Game::open(&p.0).unwrap().read_patch().unwrap();
    assert_eq!(read().settings.name.scale, 108);
    let all = read().translations;
    for scale in 109..=112 {
        fonts.name.scale = scale;
        j.apply_fonts(&w, fonts.clone()).unwrap();
    }
    let state = j.patch_state(&w).unwrap();
    assert_eq!(state.count, 25);
    assert_eq!(state.backups.len(), 3);
    assert_eq!(read().translations, all);
    let id = &state.backups[0].id;
    fs::write(p.stage(), b"busy").unwrap();
    assert!(j.restore_patch(&w, id).is_err());
    assert_eq!(read().settings.name.scale, 112);
    fs::remove_file(p.stage()).unwrap();
    j.restore_patch(&w, id).unwrap();
    assert_eq!(read().settings.name.scale, 111);
    j.delete_backup(&w, id).unwrap();
    assert!(j.restore_patch(&w, id).is_err());
    assert_eq!(read().translations, all);
}

#[test]
fn installed_patch_eligibility_follows_keys_and_context_not_row_count() {
    let (p, w, j, o) = setup("fast");
    j.run_task(&w, &Fake::default(), o, false, |_| {}).unwrap();
    let original = fs::read_to_string(p.script()).unwrap();
    let state = j.patch_state(&w).unwrap();
    assert!(state.can_export && state.can_restore);
    for changed in [
        original.replace("Spoiler 5", "Changed 5"),
        original
            .replace("Spoiler 5", "Swap")
            .replace("Spoiler 6", "Spoiler 5")
            .replace("Swap", "Spoiler 6"),
    ] {
        fs::write(p.script(), changed).unwrap();
        j.scan(&p.0).unwrap();
        let state = j.patch_state(&w).unwrap();
        assert_eq!(state.count, 25);
        assert!(!state.can_export && !state.can_restore);
        assert!(j
            .export_package(&w, &p.0.join("unsafe.dlpatch"), export("dlpatch"))
            .is_err());
    }
    j.uninstall_managed(&w).unwrap();
    assert!(!j.patch_state(&w).unwrap().backups[0].compatible);
    fs::write(p.script(), original).unwrap();
    j.scan(&p.0).unwrap();
    let backup = &j.patch_state(&w).unwrap().backups[0];
    assert!(backup.compatible);
    j.restore_patch(&w, &backup.id).unwrap();
    assert!(j.patch_state(&w).unwrap().can_export);
}

#[test]
fn standard_import_checks_digest_and_partial_consent_before_writing() {
    let (p, w, j, o) = setup("fast");
    j.run_task(&w, &Fake::default(), o, false, |_| {}).unwrap();
    let package = p.0.join("share.dlpatch");
    j.export_package(&w, &package, export("dlpatch")).unwrap();
    let q = Project::new();
    let target = Jobs::default();
    let offline = Workspace::new(q.0.join("profile"), "", "");
    target.scan(&q.0).unwrap();
    let exact = target.preview_package(&package).unwrap();
    assert_eq!(exact.status, "exact");
    assert!(target
        .install_package(&offline, &package, "stale", false)
        .is_err());
    assert!(!q.patch().exists());
    target
        .install_package(&offline, &package, &exact.digest, false)
        .unwrap();
    assert_eq!(target.patch_state(&offline).unwrap().count, 25);
    target.uninstall_managed(&offline).unwrap();
    let old = fs::read_to_string(q.script()).unwrap();
    fs::write(q.script(), format!("{old}\nlabel added:\n    \"Bonus!\"\n")).unwrap();
    target.scan(&q.0).unwrap();
    let preview = target.preview_package(&package).unwrap();
    assert_eq!(
        (preview.status.as_str(), preview.matched, preview.total),
        ("partial", 25, 26)
    );
    assert!(target
        .install_package(&offline, &package, &preview.digest, false)
        .is_err());
    assert!(!q.patch().exists());
    target
        .install_package(&offline, &package, &preview.digest, true)
        .unwrap();
    let state = target.patch_state(&offline).unwrap();
    assert!(state.can_complete && state.can_restore && !state.can_export);
    assert!(target
        .export_package(&offline, &q.0.join("partial.dlpatch"), export("dlpatch"))
        .is_err());
    let task = target.complete_patch(&offline).unwrap();
    assert_eq!((task.done, task.total), (25, 26));
    assert!(target.complete_patch(&offline).is_err());
    // A player may set up their first model after creating the offline draft.
    let online = Workspace::new(q.0.join("profile"), "http://127.0.0.1:9000", "demo");
    let rebuilt = target
        .prepare_expert(&online, task.options, Intent::Replace)
        .unwrap();
    assert_eq!((rebuilt.done, rebuilt.total), (25, 26));
    let m = Fake::default();
    target
        .run_task(&online, &m, rebuilt.options, true, |_| {})
        .unwrap();
    assert_eq!(*m.batches.lock().unwrap(), [vec!["Bonus!"]]);
    target.publish(&online).unwrap();
    assert_eq!(target.patch_state(&offline).unwrap().count, 26);
    target.uninstall_managed(&offline).unwrap();
    assert!(!q.patch().exists());
}

#[test]
fn dynamic_flow_completes_an_older_package_without_resending_protected_or_internal_values() {
    let (p, w, j, o) = setup("fast");
    let prior = j.run_task(&w, &Fake::default(), o, false, |_| {}).unwrap();
    let package = p.0.join("old.dlpatch");
    j.export_package(&w, &package, export("dlpatch")).unwrap();

    let (q, profile, target, _) = setup("expert");
    let extra = r#"
screen inventory():
    $ hint = "Spoiler collected."
    $ taken = "Spoiler already translated."
    $ private = "Spoiler unused."
    text hint
    text taken
translate None strings:
    old "Spoiler already translated."
    new "游戏已有译文"
"#;
    let old = fs::read_to_string(q.script()).unwrap();
    fs::write(q.script(), old + extra).unwrap();
    target.scan(&q.0).unwrap();
    let preview = target.preview_package(&package).unwrap();
    assert_eq!(preview.status, "partial");
    assert_eq!(
        (preview.matched, preview.total),
        (prior.done, prior.done + 1)
    );
    target
        .install_package(&profile, &package, &preview.digest, true)
        .unwrap();
    let draft = target.complete_patch(&profile).unwrap();
    assert_eq!((draft.done, draft.total), (prior.done, prior.done + 1));
    let model = Fake::default();
    target
        .run_task(&profile, &model, draft.options, true, |_| {})
        .unwrap();
    assert_eq!(*model.batches.lock().unwrap(), [vec!["Spoiler collected."]]);
    target.publish(&profile).unwrap();
    let patch = Game::open(&q.0).unwrap().read_patch().unwrap();
    assert_eq!(patch.translations.len(), prior.done + 1);
    assert_eq!(patch.translations["Spoiler collected."], "剧情 collected.");
    for (source, target) in Game::open(&p.0).unwrap().read_patch().unwrap().translations {
        assert_eq!(patch.translations[&source], target);
    }
}

#[test]
fn package_respects_target_default_table_on_import_and_export() {
    let (p, w, j, o) = setup("fast");
    j.run_task(&w, &Fake::default(), o, false, |_| {}).unwrap();
    let package = p.0.join("share.dlpatch");
    j.export_package(&w, &package, export("dlpatch")).unwrap();
    let q = Project::new();
    let file = q.0.join("game/tl/None/common.rpym");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(
        &file,
        "translate None strings:\n    old \"Spoiler 25\"\n    new \"保留 25\"\n",
    )
    .unwrap();
    let target = Jobs::default();
    let offline = Workspace::new(q.0.join("profile"), "", "");
    assert_eq!(target.scan(&q.0).unwrap().count, 24);
    let preview = target.preview_package(&package).unwrap();
    target
        .install_package(&offline, &package, &preview.digest, true)
        .unwrap();
    let installed = Game::open(&q.0).unwrap().read_patch().unwrap();
    assert!(!installed.translations.contains_key("Spoiler 25"));
    // Removing 25 also changes the context stamp of its neighbour.
    assert_eq!(installed.translations.len(), 23);
    assert_eq!(installed.translations.len(), preview.matched);
    assert!(!installed.translations.contains_key("Spoiler 1"));
    assert!(target
        .export_package(&offline, &q.0.join("partial.dlpatch"), export("dlpatch"))
        .is_err());
    let workspace = Workspace::new(q.0.join("profile"), "offline", "mock");
    target
        .run_task(
            &workspace,
            &Fake::default(),
            Options {
                mode: "fast".into(),
                ..Default::default()
            },
            false,
            |_| {},
        )
        .unwrap();
    target
        .export_package(&offline, &q.0.join("filtered.dlpatch"), export("dlpatch"))
        .unwrap();
    fs::write(
        &file,
        "translate None strings:\n    old \"Spoiler 2\"\n    new \"保留 2\"\n",
    )
    .unwrap();
    assert!(target
        .export_package(&offline, &q.0.join("stale.dlpatch"), export("dlpatch"))
        .is_err());
    assert!(!q.0.join("stale.dlpatch").exists());
}

#[test]
fn installation_rechecks_game_version_after_preview() {
    let (p, w, j, o) = setup("fast");
    let options = p.0.join("game/options.rpy");
    fs::write(&options, "define config.version = \"1.0\"\n").unwrap();
    j.scan(&p.0).unwrap();
    j.run_task(&w, &Fake::default(), o, false, |_| {}).unwrap();
    let package = p.0.join("release.dlpatch");
    j.export_package(&w, &package, export("dlpatch")).unwrap();
    j.uninstall_managed(&w).unwrap();
    let preview = j.preview_package(&package).unwrap();
    fs::write(&options, "define config.version = \"1.1\"\n").unwrap();
    assert!(j
        .install_package(&w, &package, &preview.digest, false)
        .is_err());
    assert!(!p.patch().exists());
}

#[test]
fn package_preview_waits_for_background_read_after_scanning() {
    let (p, w, j, o) = setup("fast");
    j.run_task(&w, &Fake::default(), o, false, |_| {}).unwrap();
    let package = p.0.join("scan.dlpatch");
    j.export_package(&w, &package, export("dlpatch")).unwrap();
    // Selecting a game with an import pending also starts the memory lookup.
    let j = &j;
    let reading = j.selection.lock().unwrap();
    std::thread::scope(|scope| {
        let (tx, rx) = std::sync::mpsc::channel();
        let preview = scope.spawn(move || {
            tx.send(()).unwrap();
            j.preview_package(&package)
        });
        rx.recv().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(50));
        drop(reading);
        assert_eq!(preview.join().unwrap().unwrap().matched, 25);
    });
}
