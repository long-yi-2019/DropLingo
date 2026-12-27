use super::*;
use crate::jobs::tasks::{Brain, Intent, Options, Workspace};
use serde_json::Value;
mod calibration;
mod estimates;
mod integrity;
mod live_preview;
mod preflight;
mod recovery;

#[derive(Default)]
struct Fake {
    batches: Mutex<Vec<Vec<String>>>,
    reviews: AtomicUsize,
    bad: bool,
}

impl Brain for Fake {
    fn translate(
        &self,
        batch: &[Entry],
        _context: &Value,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<String>, String> {
        assert!(!cancelled());
        self.batches
            .lock()
            .unwrap()
            .push(batch.iter().map(|e| e.source.clone()).collect());
        Ok(batch
            .iter()
            .map(|e| {
                if self.bad {
                    String::new()
                } else {
                    e.source.replace("Spoiler", "剧情").replace("Save", "保存")
                }
            })
            .collect())
    }
    fn review(
        &self,
        entries: &[Entry],
        context: &Value,
        draft: &[String],
        _: &dyn Fn() -> bool,
    ) -> Result<Vec<String>, String> {
        assert!(context["routes"]
            .as_array()
            .unwrap()
            .iter()
            .all(|route| route["id"].as_u64().unwrap() < entries.len() as u64));
        self.reviews.fetch_add(1, Ordering::SeqCst);
        Ok(draft.to_vec())
    }
}

fn setup(mode: &str) -> (Project, Workspace, Jobs, Options) {
    let project = Project::new();
    let root = Workspace::new(project.0.join("user"), "http://127.0.0.1:9000", "demo");
    let jobs = Jobs::default();
    jobs.scan(&project.exe()).unwrap();
    let config = Options {
        mode: mode.into(),
        batch_size: 8,
        ..Options::default()
    };
    (project, root, jobs, config)
}

fn workspace_db(project: &Project) -> rusqlite::Connection {
    let path = fs::read_dir(project.0.join("user/workspaces"))
        .unwrap()
        .map(|f| f.unwrap().path())
        .find(|p| p.extension().is_some_and(|ext| ext == "sqlite3"))
        .unwrap();
    rusqlite::Connection::open(path).unwrap()
}

#[test]
fn prompt_version_survives_option_edits_and_restarts() {
    let (project, root, jobs, mut config) = setup("expert");
    let task = jobs
        .prepare_expert(&root, config.clone(), Intent::Create)
        .unwrap();
    let serialized = serde_json::to_value(&task).unwrap();
    assert_eq!(serialized["promptVersion"], "0.9.1");
    assert_eq!(serialized["promptMatches"], true);
    assert_eq!(serialized["options"]["examples"], true);
    config.prompt = "保留原作停顿".into();
    jobs.save_options(&root, config.clone()).unwrap();
    drop(jobs);
    let db = workspace_db(&project);
    let version: String = db
        .query_row(
            "SELECT json_extract(options,'$.promptVersion') FROM tasks WHERE mode='expert'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(version, "0.9.1");
    let jobs = Jobs::default();
    jobs.scan(&project.0).unwrap();
    let task = jobs.tasks(&root).unwrap().pop().unwrap();
    assert!(task.compatible);
    assert_eq!(task.options, config);
    let model_change = Workspace::new(project.0.join("user"), "http://127.0.0.1:9000", "other");
    let task = jobs.tasks(&model_change).unwrap().pop().unwrap();
    assert!(!task.compatible);
    assert_eq!(serde_json::to_value(task).unwrap()["promptMatches"], true);
}

#[test]
fn legacy_expert_task_stays_editable_but_cannot_silently_resume_with_a_new_template() {
    use sha2::{Digest, Sha256};
    let (project, root, jobs, config) = setup("expert");
    let fake = Fake::default();
    jobs.prepare_expert(&root, config.clone(), Intent::Create)
        .unwrap();
    jobs.edit_row(&root, 0, "锁定 1".into(), true).unwrap();
    jobs.edit_row(&root, 1, "手改 2".into(), false).unwrap();
    // Reproduce a V0.4 task with its old valid signature, without touching user data.
    let db = workspace_db(&project);
    let legacy = r#"{"mode":"expert","style":"自然流畅","prompt":"","terms":[],"budget":4096,"batchSize":8,"concurrency":1,"review":false,"world":""}"#;
    let signature = Sha256::digest(format!(
        "DropLingo/tasks/4\0http://127.0.0.1:9000\0demo\0{legacy}"
    ));
    db.execute(
        "UPDATE tasks SET options=?1, signature=?2 WHERE mode='expert'",
        [legacy, &format!("{signature:x}")],
    )
    .unwrap();
    drop(db);
    let old = jobs
        .prepare_expert(&root, config.clone(), Intent::Resume)
        .unwrap();
    assert!(!old.compatible && old.source_matches && old.done == 2);
    let json = serde_json::to_value(&old).unwrap();
    assert_eq!(json["promptMatches"], false);
    assert_eq!(json["options"]["examples"], true);
    assert!(jobs.save_options(&root, config.clone()).is_err());
    assert!(jobs
        .retranslate(&root, &fake, &[1], config.clone())
        .is_err());
    assert!(jobs
        .run_task(&root, &fake, config.clone(), true, |_| {})
        .is_err());
    jobs.edit_row(&root, 1, "修改 2".into(), false).unwrap();
    assert_eq!(
        jobs.rows(&root, "", "all", "", 0, 10).unwrap().rows[1].target,
        "修改 2"
    );
    let rebuilt = jobs.prepare_expert(&root, config, Intent::Replace).unwrap();
    assert!(rebuilt.compatible && rebuilt.done == 2);
    assert_eq!(
        jobs.rows(&root, "", "all", "", 0, 10).unwrap().rows[1].target,
        "修改 2"
    );
    assert_eq!(
        jobs.rows(&root, "", "locked", "", 0, 10).unwrap().rows[0].target,
        "锁定 1"
    );
    assert!(fake.batches.lock().unwrap().is_empty());
}

#[test]
fn offline_editor_and_rebuild_survive_a_larger_template_reserve() {
    let (project, root, jobs, config) = setup("expert");
    jobs.prepare_expert(&root, config, Intent::Create).unwrap();
    // Previously within the V0.4 request budget, now too small for the
    // extended expert template. A player should still be able to edit.
    workspace_db(&project)
        .execute(
            "UPDATE tasks SET options=json_remove(json_set(options,'$.budget',1536,'$.prompt',?1),
        '$.promptVersion','$.examples') WHERE mode='expert'",
            ["文".repeat(1100)],
        )
        .unwrap();
    let old = jobs.tasks(&root).unwrap().pop().unwrap();
    assert!(!old.compatible);
    jobs.edit_row(&root, 0, "保留 1".into(), true).unwrap();
    let mut fresh = jobs
        .prepare_expert(&root, old.options, Intent::Replace)
        .unwrap();
    assert!(fresh.compatible && fresh.done == 1);
    let model = Fake::default();
    let error = jobs
        .run_task(&root, &model, fresh.options.clone(), true, |_| {})
        .unwrap_err();
    assert!(error.contains("预算"));
    assert!(model.batches.lock().unwrap().is_empty());
    fresh.options.budget = 4096;
    assert!(jobs.save_options(&root, fresh.options).unwrap().compatible);
}

#[test]
fn a_changed_template_version_blocks_automatic_continuation_before_billing() {
    let (project, root, jobs, config) = setup("fast");
    let fake = Fake::default();
    jobs.run_task(&root, &fake, config.clone(), false, |p| {
        if p.done > 0 {
            jobs.pause().unwrap();
        }
    })
    .unwrap_err();
    workspace_db(&project).execute(
        "UPDATE tasks SET options=json_set(options,'$.promptVersion','different') WHERE mode='fast'", [],
    ).unwrap();
    let task = jobs.tasks(&root).unwrap().pop().unwrap();
    assert_eq!(serde_json::to_value(&task).unwrap()["promptMatches"], false);
    assert!(!task.compatible);
    assert!(jobs.run_task(&root, &fake, config, true, |_| {}).is_err());
    assert_eq!(fake.batches.lock().unwrap().len(), 1);
    assert!(!project.patch().exists());
}

#[test]
fn a_new_process_skips_only_committed_batches_and_refuses_a_changed_model() {
    let (project, root, jobs, config) = setup("fast");
    let fake = Fake::default();
    let error = jobs
        .run_task(&root, &fake, config.clone(), false, |p| {
            if p.done > 0 {
                jobs.pause().unwrap();
            }
        })
        .unwrap_err();
    assert_eq!(error, "已暂停汉化。");
    assert_eq!(jobs.tasks(&root).unwrap()[0].done, 8);
    assert!(!project.patch().exists());
    drop(jobs);
    let jobs = Jobs::default();
    jobs.scan(&project.0).unwrap();
    let changed = Workspace::new(project.0.join("user"), "http://127.0.0.1:9000", "other");
    assert!(!jobs.tasks(&changed).unwrap()[0].compatible);
    assert!(jobs
        .run_task(&changed, &fake, config.clone(), true, |_| {})
        .is_err());
    let mut stale = config.clone();
    stale.style = "另一种风格".into();
    assert!(jobs.run_task(&root, &fake, stale, true, |_| {}).is_err());
    assert_eq!(fake.batches.lock().unwrap().len(), 1);
    let result = jobs.run_task(&root, &fake, config, true, |_| {}).unwrap();
    assert_eq!(result.done, 25);
    assert!(result.installed && project.patch().exists());
    assert_eq!(fake.batches.lock().unwrap().iter().flatten().count(), 25);
    jobs.uninstall().unwrap();
    assert!(!jobs.tasks(&root).unwrap()[0].installed);
}

#[test]
fn a_changed_game_invalidates_drafts_before_new_requests() {
    let (project, root, jobs, config) = setup("expert");
    jobs.prepare_expert(&root, config.clone(), Intent::Create)
        .unwrap();
    fs::write(project.script(), "label change:\n    \"New text\"\n").unwrap();
    let fake = Fake::default();
    assert!(jobs
        .run_task(&root, &fake, config.clone(), true, |_| {})
        .is_err());
    jobs.scan(&project.0).unwrap();
    assert!(!jobs.tasks(&root).unwrap()[0].source_matches);
    assert!(jobs.prepare_expert(&root, config, Intent::Resume).is_err());
    assert!(fake.batches.lock().unwrap().is_empty());
}

#[test]
fn locked_expert_edits_survive_a_rebuild_but_drafts_never_auto_publish() {
    let (project, root, jobs, mut config) = setup("expert");
    let fake = Fake::default();
    jobs.prepare_expert(&root, config.clone(), Intent::Create)
        .unwrap();
    assert!(jobs.edit_row(&root, 0, "错误 [who]".into(), true).is_err());
    jobs.edit_row(&root, 0, "保留 1".into(), true).unwrap();
    assert!(jobs.publish(&root).is_err());
    assert!(jobs
        .retranslate(&root, &fake, &[0], config.clone())
        .is_err());
    config.prompt = "自然简洁".into();
    config.concurrency = 2;
    jobs.run_task(&root, &fake, config.clone(), false, |_| {})
        .unwrap();
    assert!(!project.patch().exists());
    assert_eq!(fake.batches.lock().unwrap().iter().flatten().count(), 24);
    jobs.retranslate(&root, &fake, &[1], config).unwrap();
    jobs.publish(&root).unwrap();
    assert!(fs::read_to_string(project.patch())
        .unwrap()
        .contains("保留 1"));
    jobs.clear_task(&root, "expert").unwrap();
    assert!(jobs.tasks(&root).unwrap().is_empty());
    assert!(project.patch().exists());
}

#[test]
fn all_invalid_responses_preserve_the_previous_patch_and_report_each_fault() {
    let (project, root, jobs, config) = setup("fast");
    jobs.translate(&mut dictionary(), |_| {}).unwrap();
    let original = fs::read(project.patch()).unwrap();
    let fake = Fake {
        bad: true,
        ..Default::default()
    };
    assert!(jobs.run_task(&root, &fake, config, false, |_| {}).is_err());
    let failed = jobs.tasks(&root).unwrap().remove(0);
    assert_eq!(failed.recovery.unresolved, 25);
    assert!(!failed.installed);
    assert_eq!(original, fs::read(project.patch()).unwrap());
}

#[test]
fn quality_review_has_its_own_context_and_honours_confirmed_names() {
    let (project, root, jobs, mut config) = setup("quality");
    fs::write(project.script(),"define a = Character(\"Alice\")\nlabel start:\n    a \"Spoiler 1\"\n    a \"Spoiler [name]\"\n    a \"Spoiler 3\"\n").unwrap();
    jobs.scan(&project.0).unwrap();
    config.terms.push(crate::jobs::tasks::Term {
        kind: "character".into(),
        source: "Alice".into(),
        target: "艾莉丝".into(),
        ..Default::default()
    });
    config.review = true;
    let fake = Fake::default();
    let task = jobs.run_task(&root, &fake, config, false, |_| {}).unwrap();
    assert!(task.installed);
    assert!(fs::read_to_string(project.patch())
        .unwrap()
        .contains("艾莉丝"));
    assert_eq!(fake.reviews.load(SeqCst), 1);
}

#[test]
fn expert_exposes_alternate_occurrences_but_only_its_own_branch_context() {
    let (project, root, jobs, config) = setup("expert");
    fs::write(project.script(),"label left:\n    \"Left story\"\n    \"Fine.\"\n    return\nlabel right:\n    \"Right story\"\n    \"Fine.\"\n    return\n").unwrap();
    jobs.scan(&project.0).unwrap();
    let task = jobs.prepare_expert(&root, config, Intent::Create).unwrap();
    assert_eq!((task.total, task.flagged), (3, 1));
    let page = jobs.rows(&root, "", "flagged", "", 0, 20).unwrap();
    let ctx = jobs.context(&root, page.rows[0].id).unwrap().join(" ");
    assert!(ctx.contains("Left story") && ctx.contains("另见") && !ctx.contains("Right story"));
}

#[test]
#[ignore = "Offline, full scan + durable model simulation + publish. Set DROPLINGO_STRESS=300000 for the larger run"]
fn large_desktop_task_survives_restart_and_installs_only_once() {
    use std::{fmt::Write, time::Instant};
    let count = match std::env::var("DROPLINGO_STRESS").as_deref() {
        Ok("300000") => 300000,
        _ => 100000,
    };
    let (project, root, jobs, mut config) = setup("fast");
    config.batch_size = 24;
    let mut script = String::new();
    for n in 0..count {
        if n % 500 == 0 {
            writeln!(script, "label chapter_{n}:").unwrap();
        }
        writeln!(script, "    \"Spoiler {n} [guest].\"").unwrap();
    }
    fs::write(project.script(), script).unwrap();
    let start = Instant::now();
    let info = jobs.scan(&project.0).unwrap();
    assert_eq!(info.count, count);
    let model = Fake::default();
    let err = jobs
        .run_task(&root, &model, config.clone(), false, |p| {
            if p.done >= count / 4 {
                jobs.pause().unwrap();
            }
        })
        .unwrap_err();
    assert_eq!(err, "已暂停汉化。");
    assert!(!project.patch().exists());
    drop(jobs);
    let jobs = Jobs::default();
    jobs.scan(&project.0).unwrap();
    let committed = jobs.tasks(&root).unwrap()[0].done;
    assert!(committed >= count / 4);
    let status = jobs.run_task(&root, &model, config, true, |_| {}).unwrap();
    assert_eq!(status.done, count);
    assert!(status.installed);
    let batches = model.batches.lock().unwrap();
    assert_eq!(batches.iter().flatten().count(), count);
    assert_eq!(
        fs::read_to_string(project.patch())
            .unwrap()
            .matches("    old ")
            .count(),
        count
    );
    jobs.uninstall().unwrap();
    println!(
        "E2E lines={count} checkpoint={committed} requests={} elapsed={:?}",
        batches.len(),
        start.elapsed()
    );
}

#[test]
fn multiple_meanings_surface_after_auto_publication() {
    let (project, root, jobs, config) = setup("fast");
    fs::write(
        project.script(),
        "label left:\n    \"Spoiler 1\"\n    return\nlabel right:\n    \"Spoiler 1\"\n    return\n",
    )
    .unwrap();
    jobs.scan(&project.0).unwrap();
    let report = jobs
        .run_task(&root, &Fake::default(), config, false, |_| {})
        .unwrap();
    assert_eq!(report.flagged, 1);
    assert!(report.warnings.iter().any(|e| e.contains("复查")));
}

#[test]
fn invalid_glossary_is_rejected_before_a_paid_request() {
    let (_project, root, jobs, mut config) = setup("quality");
    config.terms.push(crate::jobs::tasks::Term {
        kind: "term".into(),
        source: "Spoiler 1".into(),
        target: "坏的译名".into(),
        ..Default::default()
    });
    let model = Fake::default();
    assert!(jobs.run_task(&root, &model, config, false, |_| {}).is_err());
    assert!(model.batches.lock().unwrap().is_empty());
}

#[test]
fn an_expert_draft_cannot_be_relabelled_or_mixed_with_a_new_provider() {
    let (project, original, jobs, config) = setup("expert");
    let fake = Fake::default();
    jobs.prepare_expert(&original, config.clone(), Intent::Create)
        .unwrap();
    jobs.edit_row(&original, 0, "我的译文 1".into(), false)
        .unwrap();
    for changed in [
        Workspace::new(project.0.join("user"), "http://127.0.0.1:9000", "other"),
        Workspace::new(project.0.join("user"), "http://127.0.0.1:9001", "demo"),
    ] {
        let mut updated = config.clone();
        updated.prompt = "改用正式风格".into();
        assert!(jobs.save_options(&changed, updated).is_err());
        assert!(jobs
            .retranslate(&changed, &fake, &[1], config.clone())
            .is_err());
        assert!(!jobs.tasks(&changed).unwrap()[0].compatible);
        assert_eq!(
            jobs.rows(&changed, "", "all", "", 0, 10).unwrap().rows[0].target,
            "我的译文 1"
        );
    }
    assert!(fake.batches.lock().unwrap().is_empty());
    assert!(jobs.tasks(&original).unwrap()[0].compatible);
}

#[test]
fn a_missing_task_list_does_not_permit_overwriting_expert_work() {
    let (_project, root, jobs, config) = setup("expert");
    jobs.prepare_expert(&root, config.clone(), Intent::Create)
        .unwrap();
    jobs.edit_row(&root, 0, "我的译文 1".into(), false).unwrap();
    assert!(jobs.prepare_expert(&root, config, Intent::Create).is_err());
    assert_eq!(jobs.tasks(&root).unwrap()[0].done, 1);
}

#[test]
fn glossary_changes_recheck_existing_sentences_without_overwriting_locks() {
    let (_project, root, jobs, mut config) = setup("expert");
    jobs.prepare_expert(&root, config.clone(), Intent::Create)
        .unwrap();
    jobs.edit_row(&root, 0, "剧透 1".into(), true).unwrap();
    config.terms.push(crate::jobs::tasks::Term {
        source: "Spoiler".into(),
        target: "剧情".into(),
        kind: "term".into(),
        ..Default::default()
    });
    let status = jobs.save_options(&root, config.clone()).unwrap();
    let row = jobs
        .rows(&root, "", "all", "", 0, 10)
        .unwrap()
        .rows
        .remove(0);
    assert!(status.flagged > 0 && row.issue.contains("术语"));
    assert_eq!(row.target, "剧透 1");
    assert!(row.locked);
    jobs.edit_row(&root, 1, "剧透 2".into(), false).unwrap();
    assert!(jobs.rows(&root, "", "all", "", 0, 10).unwrap().rows[1]
        .issue
        .contains("术语"));
    config.terms[0].target = "剧透".into();
    jobs.save_options(&root, config).unwrap();
    let page = jobs.rows(&root, "", "all", "", 0, 10).unwrap();
    assert!(page.rows[..2].iter().all(|r| r.issue.is_empty()));
    assert!(page.rows[0].locked);
}
mod engine;
mod pipeline;

mod incremental;

#[test]
fn patch_backup_is_created_when_automatic_publication_replaces_an_install() {
    let (p, w, j, o) = setup("fast");
    j.run_task(&w, &Fake::default(), o.clone(), false, |_| {})
        .unwrap();
    let db = workspace_db(&p);
    let old = fs::read_to_string(p.script()).unwrap();
    fs::write(p.script(), old.replace("Spoiler", "More")).unwrap();
    j.scan(&p.0).unwrap();
    j.run_task(&w, &Fake::default(), o, false, |_| {}).unwrap();
    let backups = db.query_row("SELECT COUNT(*) FROM patch_backups", [], |row| {
        row.get::<_, usize>(0)
    });
    assert_eq!(backups.unwrap_or(0), 1);
}

mod refusals;
mod sharing;
