use super::*;
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

mod memory;
mod stress;

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "DropLingo 存储测试 {}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        Self(root)
    }

    fn open(&self, name: &str, mode: &str) -> Store {
        let game = self.0.join(name).join("game");
        fs::create_dir_all(&game).unwrap();
        Store::open(&self.0.join("data"), &game, mode).unwrap()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn each_game_has_a_single_local_sqlite_database_outside_game_files() {
    let project = Project::new();
    drop(project.open("星夜", "quick"));
    drop(project.open("星夜", "expert"));
    drop(project.open("花海", "quick"));
    let files = fs::read_dir(project.0.join("data/workspaces")).unwrap();
    let mut count = 0;
    for file in files {
        assert!(fs::read(file.unwrap().path())
            .unwrap()
            .starts_with(b"SQLite format 3\0"));
        count += 1;
    }
    assert_eq!(count, 2);
    assert_eq!(
        fs::read_dir(project.0.join("星夜/game")).unwrap().count(),
        0
    );
}

fn lines() -> impl Iterator<Item = Seed> {
    ["Wake up!", "Welcome [name]", "Back", "Look_around"]
        .into_iter()
        .enumerate()
        .map(|(id, source)| Seed {
            id,
            source: source.into(),
            scene: if id < 2 { "序幕" } else { "分支" }.into(),
            speaker: "a".into(),
            ambiguous: id == 2,
        })
}

fn update(id: usize, target: &str) -> Update {
    Update {
        id,
        target: target.into(),
        locked: false,
        issue: String::new(),
    }
}

fn started(project: &Project) -> Store {
    let mut db = project.open("星夜", "expert");
    db.start("story", "model", "{}", lines(), false).unwrap();
    db
}

#[test]
fn reopening_resumes_only_the_selected_game_and_mode() {
    let project = Project::new();
    let mut db = started(&project);
    db.save(&[update(0, "醒醒！")]).unwrap();
    db.update_options("sig2", r#"{"terms":["Alice"]}"#).unwrap();
    drop(db);
    assert!(project.open("星夜", "quick").status().unwrap().is_none());
    assert!(project.open("花海", "expert").status().unwrap().is_none());
    let mut reopened = project.open("星夜", "expert");
    let status = reopened.status().unwrap().unwrap();
    assert_eq!(status.source, "story");
    assert_eq!(status.signature, "sig2");
    assert_eq!(status.options, r#"{"terms":["Alice"]}"#);
    assert_eq!((status.done, status.total, status.flagged), (1, 4, 1));
    assert_eq!(
        reopened.translated().unwrap(),
        HashMap::from([(0, "醒醒！".into())])
    );
    reopened.clear().unwrap();
    assert!(reopened.status().unwrap().is_none());
    assert!(reopened.translated().unwrap().is_empty());
}

#[test]
fn sudden_process_exit_preserves_the_committed_batch_but_not_a_partial_restart() {
    use std::process::{self, Command};
    const EXIT_CODE: i32 = 73;
    const CHILD: &str = "DROPLINGO_TEST_CRASH_ROOT";
    if let Some(path) = std::env::var_os(CHILD) {
        let root = PathBuf::from(path);
        let mut db = Store::open(&root.join("data"), &root.join("星夜/game"), "expert").unwrap();
        db.save(&[update(0, "已提交")]).unwrap();
        let interrupted = lines().inspect(|row| {
            if row.id == 2 {
                // Bypass connection and transaction destructors while half the
                // replacement rows are inserted.
                process::exit(EXIT_CODE);
            }
        });
        db.start("replacement", "new", "{}", interrupted, false)
            .unwrap();
        panic!("replacement was expected to be interrupted");
    }

    let project = Project::new();
    drop(started(&project));
    let status = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "store::tests::sudden_process_exit_preserves_the_committed_batch_but_not_a_partial_restart"])
        .env(CHILD, &project.0)
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(EXIT_CODE));
    let recovered = project.open("星夜", "expert");
    assert_eq!(recovered.status().unwrap().unwrap().source, "story");
    assert_eq!(
        recovered.translated().unwrap(),
        HashMap::from([(0, "已提交".into())])
    );
    assert_eq!(recovered.page("", "pending", "", 0, 4).unwrap().total, 3);
}

#[test]
fn failed_batches_and_invalid_replacement_leave_the_previous_task_intact() {
    let project = Project::new();
    let mut db = started(&project);
    db.save(&[update(0, "醒醒！")]).unwrap();
    for bad in [
        update(1, "变量消失"),
        update(0, "重复"),
        update(4, "行号不存在"),
    ] {
        assert!(db.save(&[update(0, "更改"), bad]).is_err());
    }
    assert!(db
        .start("new", "sig", "{}", lines().filter(|r| r.id != 1), false)
        .is_err());
    assert!(db
        .start("new", "sig", "{}", std::iter::empty(), false)
        .is_err());
    let reopened = project.open("星夜", "expert");
    let status = reopened.status().unwrap().unwrap();
    assert_eq!(
        (status.source.as_str(), status.done, status.total),
        ("story", 1, 4)
    );
    assert_eq!(
        reopened.translated().unwrap(),
        HashMap::from([(0, "醒醒！".into())])
    );
}

#[test]
fn only_explicitly_preserved_locks_survive_restart_with_the_same_script() {
    let project = Project::new();
    let mut db = started(&project);
    let locked_line = || Update {
        locked: true,
        ..update(1, "欢迎 [name]")
    };
    db.save(&[update(0, "醒醒！"), locked_line()]).unwrap();
    db.start("story", "model2", "{}", lines(), true).unwrap();
    assert_eq!(
        db.translated().unwrap(),
        HashMap::from([(1, "欢迎 [name]".into())])
    );
    assert_eq!(db.locked().unwrap(), HashSet::from([1]));
    db.start("story", "model2", "{}", lines(), false).unwrap();
    assert!(db.translated().unwrap().is_empty());
    db.save(&[locked_line()]).unwrap();
    db.start("changed", "model2", "{}", lines(), true).unwrap();
    assert!(db.translated().unwrap().is_empty());
    assert!(db.locked().unwrap().is_empty());
}

#[test]
fn stale_windows_cannot_replace_edits_even_after_a_task_was_cleared() {
    let project = Project::new();
    let mut old = project.open("星夜", "expert");
    let mut current = started(&project);
    let mut stale = project.open("星夜", "expert");
    current.save(&[update(0, "新译文")]).unwrap();
    assert!(stale.save(&[update(0, "旧译文")]).is_err());
    assert!(stale.clear().is_err());
    assert_eq!(current.translated().unwrap()[&0], "新译文");
    current.clear().unwrap();
    assert!(old.start("story", "model", "{}", lines(), false).is_err());
}

#[test]
fn search_counts_matching_rows_before_paging_and_tracks_edits_after_install() {
    let project = Project::new();
    let mut db = started(&project);
    db.save(&[
        Update {
            locked: true,
            issue: "术语".into(),
            ..update(0, "快醒来")
        },
        update(1, "欢迎 [name]"),
        Update {
            issue: "短句".into(),
            ..update(2, "回去")
        },
        update(3, "看一看"),
    ])
    .unwrap();
    db.installed(true).unwrap();
    assert!(db.status().unwrap().unwrap().installed);
    let flagged = db.page("", "flagged", "", 1, 1).unwrap();
    assert_eq!(
        (flagged.total, flagged.rows.len(), flagged.rows[0].id),
        (2, 1, 2)
    );
    assert!(flagged.rows[0].ambiguous);
    assert_eq!(db.status().unwrap().unwrap().flagged, 2);
    assert_eq!(db.scenes().unwrap(), ["序幕", "分支"]);
    assert_eq!(db.page("", "done", "序幕", 0, 4).unwrap().total, 2);
    assert_eq!(db.page("_", "all", "", 0, 4).unwrap().total, 1);
    assert_eq!(db.page("欢迎", "done", "分支", 0, 4).unwrap().total, 0);
    let locked = db.page("快醒", "locked", "", 0, 4).unwrap();
    let first = &locked.rows[0];
    assert_eq!(
        (
            first.source.as_str(),
            first.speaker.as_str(),
            first.issue.as_str()
        ),
        ("Wake up!", "a", "术语")
    );
    db.save(&[update(0, "醒醒！")]).unwrap();
    let status = db.status().unwrap().unwrap();
    assert_eq!(
        (status.installed, status.flagged, status.done),
        (false, 1, 4)
    );
    assert!(db.locked().unwrap().is_empty());
    assert!(db.page("", "invalid", "", 0, 4).is_err());
    assert!(db.page("", "all", "", 0, 0).is_err());
    assert!(db.page("", "all", "", 0, 201).is_err());
    db.start("story", "model2", "{}", lines(), false).unwrap();
    assert_eq!(db.page("", "pending", "", 0, 4).unwrap().total, 4);
}

#[test]
fn publishing_one_mode_marks_the_previous_installed_task_as_replaced() {
    let project = Project::new();
    let mut expert = started(&project);
    let mut fast = project.open("星夜", "fast");
    fast.start("story", "model", "{}", lines(), false).unwrap();
    for db in [&mut expert, &mut fast] {
        db.save(&[
            update(0, "醒醒！"),
            update(1, "欢迎 [name]"),
            update(2, "回去"),
            update(3, "看一看"),
        ])
        .unwrap();
        db.installed(true).unwrap();
        assert!(db.status().unwrap().unwrap().installed);
    }
    let replaced = project.open("星夜", "expert").status().unwrap().unwrap();
    assert!(!replaced.installed);
    assert_eq!(replaced.done, 4);
}

#[test]
fn rechecking_terms_updates_only_issues_and_configuration_or_neither() {
    let project = Project::new();
    let mut db = started(&project);
    db.save(&[
        Update {
            locked: true,
            ..update(0, "起床")
        },
        update(2, "返回"),
    ])
    .unwrap();
    assert_eq!(
        db.translated_issues().unwrap(),
        [(0, "起床".into(), "".into()), (2, "返回".into(), "".into()),]
    );
    for invalid in [1, 5] {
        assert!(db
            .update_options_and_issues("bad", "bad", &[(0, "冲突"), (invalid, "冲突")])
            .is_err());
    }
    let original = db.status().unwrap().unwrap();
    assert_eq!(
        (
            original.signature.as_str(),
            original.options.as_str(),
            original.flagged
        ),
        ("model", "{}", 1)
    );
    assert!(db.translated_issues().unwrap()[0].2.is_empty());
    db.save(&[update(1, "来吧 [name]"), update(3, "看看")])
        .unwrap();
    db.installed(true).unwrap();
    db.update_options_and_issues("new", r#"{"terms":[]}"#, &[(0, "术语"), (2, "术语")])
        .unwrap();
    let status = db.status().unwrap().unwrap();
    assert_eq!(
        (status.flagged, status.done, status.installed),
        (2, 4, true)
    );
    assert_eq!(
        (status.signature.as_str(), status.options.as_str()),
        ("new", r#"{"terms":[]}"#)
    );
    assert_eq!(
        db.translated_issues().unwrap()[0],
        (0, "起床".into(), "术语".into())
    );
    db.update_options_and_issues("next", "{}", &[(0, "")])
        .unwrap();
    assert_eq!(db.status().unwrap().unwrap().flagged, 1);
    assert_eq!(db.locked().unwrap(), HashSet::from([0]));
    assert_eq!(db.translated_issues().unwrap()[2].2, "术语");
}

#[test]
fn pipeline_drafts_and_corrections_survive_restart_and_rollback_as_a_unit() {
    let project = Project::new();
    let mut db = started(&project);
    db.checkpoint_draft(&[(0, "初稿".into())], &[]).unwrap();
    assert_eq!(db.status().unwrap().unwrap().done, 0);
    assert_eq!(db.drafts().unwrap()[&0], "初稿");
    let mut u = update(0, "醒醒");
    u.issue = "术语异常".into();
    db.save_auto(&[u], &[(0, "初稿".into())], Some(("polish", 1, 4)))
        .unwrap();
    drop(db);
    let mut db = project.open("星夜", "expert");
    assert!(db.drafts().unwrap().is_empty());
    assert!(db
        .save_auto(&[update(1, "不带变量")], &[], Some(("polish", 2, 4)))
        .is_err());
    let status = db.status().unwrap().unwrap();
    assert_eq!(
        (
            status.stage.as_str(),
            status.stage_done,
            status.stage_total,
            status.corrected
        ),
        ("polish", 1, 4, 1)
    );
    let page = db.page("术语", "corrected", "", 0, 30).unwrap();
    assert_eq!(page.rows[0].original_target, "初稿");
    assert_eq!(
        serde_json::to_value(&page.rows[0]).unwrap()["originalTarget"],
        "初稿"
    );
    db.save_auto(
        &[update(0, "快醒醒")],
        &[(0, "醒醒".into())],
        Some(("complete", 4, 4)),
    )
    .unwrap();
    assert_eq!(
        db.page("", "all", "", 0, 30).unwrap().rows[0].original_target,
        "初稿"
    );
    db.save(&[update(0, "初稿")]).unwrap();
    assert_eq!(db.status().unwrap().unwrap().corrected, 0);
    db.checkpoint_draft(&[(1, "欢迎 [name]".into())], &[])
        .unwrap();
    db.clear().unwrap();
    db.start("new", "new", "{}", lines(), false).unwrap();
    assert!(db.drafts().unwrap().is_empty());
    assert_eq!(db.status().unwrap().unwrap().stage, "translating");
}
