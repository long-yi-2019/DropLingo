//! Opt-in, offline migration on an explicitly prepared disposable copy.
//! The original patch and local dictionary are never part of source control.
use droplingo_core::Game;
use droplingo_desktop::jobs::{tasks::Workspace, Jobs};
use std::{collections::BTreeMap, fs, path::PathBuf};

#[test]
#[ignore = "requires a private, disposable game copy and a checked local dictionary"]
fn offline_display_upgrade() {
    let root = PathBuf::from(std::env::var_os("DROPLINGO_DISPLAY_FIXTURE").unwrap())
        .canonicalize()
        .unwrap();
    let qa = root.join("qa");
    let path = root.join("CosyCafe-0.14.2-pc");
    for folder in [&qa, &path, &path.join("game")] {
        assert_eq!(folder.canonicalize().unwrap(), *folder);
    }
    let patch = path.join("game/zz_droplingo.rpy");
    assert_eq!(patch.canonicalize().unwrap(), patch);
    let original = fs::read(qa.join("original-v100.rpy")).unwrap();
    assert!(fs::read(&patch).unwrap() == original);
    let w = Workspace::new(qa.join("workspace"), "", "offline");
    let jobs = Jobs::default();
    let game = Game::open(&path).unwrap();
    let before = game.read_patch().unwrap().translations;
    assert_eq!(before.len(), 25744);
    let info = jobs.scan(&path).unwrap();
    let report = jobs.inspect_integrity(Some(&w), None).unwrap();
    let d = report.display;
    let edits: BTreeMap<String, String> =
        serde_json::from_slice(&fs::read(qa.join("display-edits.json")).unwrap()).unwrap();
    println!(
        "unique={} old={} missing={} auto-reuse={} dictionary={} review={} pending={} manual={}",
        info.count,
        before.len(),
        d.missing,
        d.reused,
        d.dictionary,
        d.conflicts,
        d.pending,
        edits.len()
    );
    assert!(d.blocked.is_empty(), "{}", d.blocked);
    assert_eq!(info.count - before.len(), d.missing);
    assert_eq!(d.rows.len(), d.missing);
    for r in &d.rows {
        assert!(
            !r.target.is_empty() || edits.contains_key(&r.source),
            "missing {}:{}",
            r.file,
            r.line
        );
    }
    let after = jobs.repair_displays(&w, None, &d.ticket, edits).unwrap();
    assert_eq!(after.missing_keys, 0);
    let rows = game.read_patch().unwrap().translations;
    assert!(before.iter().all(|(k, v)| rows.get(k) == Some(v)));
    for (k, v) in [
        ("LARGE", "大"),
        ("GALLERY", "画廊"),
        ("LOAD", "读档"),
        ("START", "开始游戏"),
    ] {
        assert_eq!(rows[k], v);
    }
    let backups = jobs.patch_state(&w).unwrap().backups;
    assert!(backups[0].compatible);
    let file = root.join("CosyCafe-0.14.2-zh.dlpatch");
    let options = droplingo_desktop::jobs::tasks::patches::ExportOptions {
        author: "Local".into(),
        patch_version: "1.0.1".into(),
        format: "dlpatch".into(),
        terms: Vec::new(),
    };
    jobs.export_package(&w, &file, options).unwrap();
    jobs.restore_patch(&w, &backups[0].id).unwrap();
    assert!(game.read_patch().unwrap().translations == before);
    let preview = jobs.preview_package(&file).unwrap();
    jobs.install_package(&w, &file, &preview.digest, false)
        .unwrap();
    assert!(game.read_patch().unwrap().translations == rows);
    println!(
        "preserved={} installed={} missing={}",
        before.len(),
        rows.len(),
        after.display.missing
    );
}
