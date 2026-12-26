use super::*;
use crate::store::memory::*;

#[test]
fn replacing_a_task_preserves_the_last_unlocked_human_translation() {
    let project = Project::new();
    let mut db = started(&project);
    db.save(&[update(0, "早啊")]).unwrap();
    db.start("new", "model", "{}", lines(), false).unwrap();
    drop(db);

    let root = project.0.join("data");
    let game = project.0.join("星夜/game");
    assert!(project
        .open("星夜", "expert")
        .translated()
        .unwrap()
        .is_empty());
    let sources = list(&root, &game, "expert").unwrap();
    assert_eq!(sources.len(), 1);
    assert!(sources[0].current && sources[0].history);
    assert_eq!((sources[0].done, sources[0].total), (1, 4));
    assert_eq!(sources[0].name, "星夜");
    fs::remove_dir(&game).unwrap();
    drop(project.open("新游戏", "expert"));
    let sources = list(&root, &project.0.join("新游戏/game"), "expert").unwrap();
    assert!(!sources[0].current);
    let old = load(&root, &sources[0].id, "expert").unwrap();
    assert_eq!((old.source.as_str(), old.options.as_str()), ("story", "{}"));
    assert_eq!(old.rows[0].target.as_deref(), Some("早啊"));
    assert!(old.rows[0].manual && !old.rows[0].locked);
    assert_eq!(old.rows[1].target, None);
}

#[test]
fn stale_source_ids_cannot_select_or_delete_another_version_or_mode() {
    let project = Project::new();
    let root = project.0.join("data");
    let game = project.0.join("星夜/game");
    let mut db = started(&project);
    let mut fast = project.open("星夜", "fast");
    fast.start("story", "model", "{}", lines(), false).unwrap();
    for store in [&mut db, &mut fast] {
        store.save(&[update(0, "第一稿")]).unwrap();
    }
    let first = list(&root, &game, "expert").unwrap().remove(0);
    assert!(!first.history && first.current);
    assert!(load(&root, &first.id, "fast").is_err());
    assert!(forget(&root, &first.id, "expert").is_err());
    for store in [&mut db, &mut fast] {
        store.start("v2", "model", "{}", lines(), false).unwrap();
        store.save(&[update(0, "第二稿")]).unwrap();
    }
    assert!(load(&root, &first.id, "expert").is_err());
    let previous = || {
        list(&root, &game, "expert")
            .unwrap()
            .into_iter()
            .find(|s| s.history)
            .unwrap()
    };
    let old = previous();
    assert!(forget(&root, &old.id, "fast").is_err());
    db.start("v3", "model", "{}", lines(), false).unwrap();
    db.save(&[update(0, "第三稿")]).unwrap();
    assert!(load(&root, &old.id, "expert").is_err());
    assert!(forget(&root, &old.id, "expert").is_err());
    let second = previous();
    assert_eq!(
        load(&root, &second.id, "expert").unwrap().rows[0]
            .target
            .as_deref(),
        Some("第二稿")
    );
    forget(&root, &second.id, "expert").unwrap();
    assert!(load(&root, &second.id, "expert").is_err());
    assert_eq!(db.translated().unwrap()[&0], "第三稿");
    assert_eq!(list(&root, &game, "fast").unwrap().len(), 2);
    fast.clear().unwrap();
    assert!(list(&root, &game, "fast").unwrap().is_empty());
    assert_eq!(list(&root, &game, "expert").unwrap().len(), 1);
}

#[test]
fn ui_lookup_filters_dialogue_ambiguity_conflicts_and_other_modes() {
    let project = Project::new();
    let root = project.0.join("data");
    for (name, mode, target) in [
        ("春", "expert", "欢迎 [name]"),
        ("秋", "expert", "你好 [name]"),
        ("秋", "fast", "欢迎 [name]"),
    ] {
        let mut db = project.open(name, mode);
        let policy = StartPolicy {
            stamps: ["ui:a", "ui:b", "ui:c", "say:d"].map(String::from).into(),
            ..Default::default()
        };
        db.start_with_memory("fp", "m", "{}", lines(), policy, &[])
            .unwrap();
        db.save_auto(
            &[
                update(0, if mode == "fast" { "起床" } else { "早" }),
                update(1, target),
                update(2, "返回"),
                update(3, "环顾"),
            ],
            &[],
            None,
        )
        .unwrap();
    }
    let sources = lines().map(|l| l.source).collect::<Vec<_>>();
    let result = interfaces(&root, "expert", &sources).unwrap();
    assert_eq!(result, HashMap::from([("Wake up!".into(), "早".into())]));
    assert!(interfaces(&root, "expert", &sources[1..])
        .unwrap()
        .is_empty());
}

#[test]
fn shared_ui_excludes_private_choices_and_unfinished_polish_in_the_source_game() {
    let project = Project::new();
    let root = project.0.join("data");
    let mut db = project.open("月夜", "expert");
    let lookup = || {
        interfaces(&root, "expert", &["Save".into()])
            .unwrap()
            .remove("Save")
    };
    let row = Seed {
        id: 0,
        source: "Save".into(),
        speaker: String::new(),
        scene: String::new(),
        ambiguous: false,
    };
    let policy = StartPolicy {
        stamps: vec!["ui:save".into()],
        ..Default::default()
    };
    db.start_with_memory("menu", "m", "{}", std::iter::once(row), policy, &[])
        .unwrap();
    db.save_auto(&[update(0, "存档")], &[], None).unwrap();
    assert_eq!(lookup().as_deref(), Some("存档"));
    for options in [
        r#"{"sharedUi":false}"#,
        r#"{"prompt":"本作的存档叫封印"}"#,
        r#"{"rules":[{"stage":"post","from":"存档","to":"封印","enabled":true}]}"#,
        r#"{"terms":[{"source":"Save","target":"封印"}]}"#,
        r#"{"polish":true}"#,
        "invalid",
    ] {
        db.update_options("m", options).unwrap();
        assert_eq!(lookup(), None, "ineligible source: {options}");
    }
    db.update_options(
        "m",
        r#"{"polish":true,"terms":[{"source":"Moon","target":"月"}]}"#,
    )
    .unwrap();
    db.save_auto(&[], &[], Some(("polish", 0, 1))).unwrap();
    assert_eq!(lookup(), None);
    db.save_auto(&[], &[], Some(("complete", 1, 1))).unwrap();
    assert_eq!(lookup().as_deref(), Some("存档"));
    db.save(&[Update {
        locked: true,
        ..update(0, "存档")
    }])
    .unwrap();
    assert_eq!(lookup(), None);
    db.save(&[update(0, "封印灵魂")]).unwrap();
    assert_eq!(lookup(), None);
}

fn inheritance() -> StartPolicy {
    StartPolicy {
        stamps: ["say:a", "say:b", "ui:c", "ui:d"].map(String::from).into(),
        inherited: HashMap::from([
            (
                0,
                Inherited {
                    target: "醒醒".into(),
                    manual: true,
                    locked: false,
                    issue: "称谓".into(),
                },
            ),
            (
                1,
                Inherited {
                    target: "早 [name]".into(),
                    manual: false,
                    locked: true,
                    issue: String::new(),
                },
            ),
        ]),
        references: HashMap::from([(3, ("Look around".into(), "看看周围".into()))]),
        ..Default::default()
    }
}

#[test]
fn inherited_rows_and_references_commit_and_rollback_with_their_snapshot() {
    let project = Project::new();
    let root = project.0.join("data");
    let game = project.0.join("星夜/game");
    let mut db = started(&project);
    db.save(&[update(0, "原稿")]).unwrap();
    db.start_with_memory("next", "model", "{}", lines(), inheritance(), &[])
        .unwrap();
    drop(db);
    let mut db = project.open("星夜", "expert");
    let old = list(&root, &game, "expert")
        .unwrap()
        .into_iter()
        .find(|s| s.history)
        .unwrap();
    let mut bad_translation = inheritance();
    bad_translation.inherited.get_mut(&1).unwrap().target = "姓名丢失".into();
    let mut bad_id = inheritance();
    bad_id.references.insert(9, ("Wrong".into(), "错误".into()));
    let mut bad_stamps = inheritance();
    bad_stamps.stamps.pop();
    for invalid in [bad_translation, bad_id, bad_stamps] {
        assert!(db
            .start_with_memory("bad", "bad", "{}", lines(), invalid, &[])
            .is_err());
    }
    let status = db.status().unwrap().unwrap();
    assert_eq!(status.source, "next");
    assert_eq!(
        (status.done, status.total, status.reused, status.flagged),
        (2, 4, 2, 2)
    );
    assert_eq!(db.locked().unwrap(), HashSet::from([1]));
    assert_eq!(db.inherited_ids().unwrap(), HashSet::from([0, 1]));
    assert_eq!(
        db.references().unwrap()[&3],
        ("Look around".into(), "看看周围".into())
    );
    assert_eq!(
        load(&root, &old.id, "expert").unwrap().rows[0]
            .target
            .as_deref(),
        Some("原稿")
    );
    db.save_auto(&[update(0, "醒醒")], &[], None).unwrap();
    let current = db.snapshot().unwrap().unwrap();
    assert_eq!(current.rows[0].stamp, "say:a");
    assert!(current.rows[0].manual && !current.rows[1].manual);
    assert!(db.inherited_ids().unwrap().contains(&0));
    db.commit_batch(&[update(0, "新机翻")], &[], None, &[reuse::Answer::Hit(1)])
        .unwrap();
    assert_eq!(db.reused().unwrap(), 3);
    assert!(!db.snapshot().unwrap().unwrap().rows[0].manual);
    assert_eq!(db.inherited_ids().unwrap(), HashSet::from([1]));
    db.start("next", "new", "{}", lines(), true).unwrap();
    assert_eq!(db.locked().unwrap(), HashSet::from([1]));
    assert!(db.references().unwrap().is_empty());
    assert!(db.inherited_ids().unwrap().is_empty());
    assert_eq!(db.reused().unwrap(), 0);
    db.clear().unwrap();
    assert!(db.snapshot().unwrap().is_none());
}

#[test]
fn a_legacy_workspace_is_readable_without_migration_until_opened_by_its_owner() {
    let project = Project::new();
    let root = project.0.join("data");
    let folder = root.join("workspaces");
    let game = project.0.join("星夜/game");
    fs::create_dir_all(&folder).unwrap();
    fs::create_dir_all(&game).unwrap();
    let canonical = fs::canonicalize(&game).unwrap();
    let key = format!(
        "{:x}",
        Sha256::digest(canonical.as_os_str().as_encoded_bytes())
    );
    let path = folder.join(format!("{key}.sqlite3"));
    let legacy = Connection::open(&path).unwrap();
    legacy.execute_batch(
        "CREATE TABLE tasks (mode TEXT PRIMARY KEY,revision INTEGER,source TEXT,signature TEXT,
             options TEXT,total INTEGER,done INTEGER,flagged INTEGER,installed INTEGER);
         CREATE TABLE entries (mode TEXT,id INTEGER,source TEXT,speaker TEXT,scene TEXT,ambiguous INTEGER,
             target TEXT, locked INTEGER, issue TEXT, PRIMARY KEY(mode,id),UNIQUE(mode,source)) WITHOUT ROWID;
         INSERT INTO tasks VALUES('expert',7,'before','old','{}',1,1,0,0);
         INSERT INTO entries VALUES('expert',0,'Wake up!','a','序幕',0,'起床',1,'');"
    ).unwrap();
    drop(legacy);
    fs::write(folder.join(format!("{}.sqlite3", "a".repeat(64))), b"bad").unwrap();
    let initial = fs::read(&path).unwrap();
    let old = list(&root, &game, "expert").unwrap().remove(0);
    assert!(old.name.contains(&key[..8]));
    let row = load(&root, &old.id, "expert").unwrap().rows.remove(0);
    assert!(row.locked && !row.manual && row.stamp.is_empty());
    assert!(interfaces(&root, "expert", &["Wake up!".into()])
        .unwrap()
        .is_empty());
    assert_eq!(fs::read(&path).unwrap(), initial);
    let mut db = project.open("星夜", "expert");
    assert_eq!(list(&root, &game, "expert").unwrap()[0].name, "星夜");
    assert_eq!(db.translated().unwrap()[&0], "起床");
    db.save(&[update(0, "起来了")]).unwrap();
    assert!(db.snapshot().unwrap().unwrap().rows[0].manual);
}

#[test]
fn stamp_backfill_requires_an_exact_scan_and_cannot_overwrite_a_newer_window() {
    let project = Project::new();
    let mut db = started(&project);
    db.save(&[update(0, "快醒醒")]).unwrap();
    let mut other = project.open("星夜", "expert");
    let stamps = ["say:a", "say:b", "ui:c", "choice:d"].map(String::from);
    assert!(db.missing_stamps().unwrap());
    assert!(db.bind_stamps("changed", &stamps).is_err());
    assert!(db.bind_stamps("story", &stamps[1..]).is_err());
    let mut incomplete = stamps.clone();
    incomplete[3].clear();
    assert!(db.bind_stamps("story", &incomplete).is_err());
    assert!(other
        .snapshot()
        .unwrap()
        .unwrap()
        .rows
        .iter()
        .all(|row| row.stamp.is_empty()));
    db.bind_stamps("story", &stamps).unwrap();
    assert!(!db.missing_stamps().unwrap());
    assert!(other.bind_stamps("story", &stamps).is_err());
    let reopened = project.open("星夜", "expert");
    let rows = reopened.snapshot().unwrap().unwrap().rows;
    assert_eq!(rows[0].target.as_deref(), Some("快醒醒"));
    assert!(rows[0].manual);
    assert_eq!(
        rows.into_iter().map(|r| r.stamp).collect::<Vec<_>>(),
        stamps
    );
    assert_eq!(reopened.counters().unwrap(), (1, 1, 0));
}

#[test]
fn translation_count_alone_does_not_finish_polish_in_current_or_previous_tasks() {
    let project = Project::new();
    let mut db = started(&project);
    let root = project.0.join("data");
    let game = project.0.join("星夜/game");
    let read = |history| {
        let source = list(&root, &game, "expert")
            .unwrap()
            .into_iter()
            .find(|s| s.history == history)
            .unwrap();
        load(&root, &source.id, "expert").unwrap()
    };
    let translated = [
        update(0, "起床"),
        update(1, "早 [name]"),
        update(2, "返回"),
        update(3, "看看"),
    ];
    db.save_auto(&translated, &[], Some(("polish", 1, 4)))
        .unwrap();
    assert_eq!(db.counters().unwrap().0, 4);
    assert!(!db.snapshot().unwrap().unwrap().finished);
    assert!(!read(false).finished);
    db.start("v2", "model", "{}", lines(), false).unwrap();
    db.save_auto(&translated, &[], Some(("complete", 4, 4)))
        .unwrap();
    assert!(db.snapshot().unwrap().unwrap().finished);
    assert!(read(false).finished);
    assert!(!read(true).finished);
    db.start("v3", "model", "{}", lines(), false).unwrap();
    assert!(!db.snapshot().unwrap().unwrap().finished);
    assert!(read(true).finished);
}

#[test]
fn unknown_completion_in_previous_schema_stays_false_before_and_after_migration() {
    let project = Project::new();
    let mut db = started(&project);
    db.save_auto(&[update(0, "起床")], &[], None).unwrap();
    db.start("v2", "model", "{}", lines(), false).unwrap();
    db.db
        .execute("ALTER TABLE past_tasks DROP COLUMN finished", [])
        .unwrap();
    db.db
        .execute("ALTER TABLE past_entries DROP COLUMN issue", [])
        .unwrap();
    drop(db);
    let root = project.0.join("data");
    let game = project.0.join("星夜/game");
    let old = list(&root, &game, "expert").unwrap().remove(0);
    assert!(!load(&root, &old.id, "expert").unwrap().finished);
    let mut db = project.open("星夜", "expert");
    assert!(!load(&root, &old.id, "expert").unwrap().finished);
    db.save_auto(&[update(0, "醒醒")], &[], None).unwrap();
    db.start("v3", "model", "{}", lines(), false).unwrap();
    let second = list(&root, &game, "expert").unwrap().remove(0);
    assert!(!load(&root, &second.id, "expert").unwrap().finished);
}
