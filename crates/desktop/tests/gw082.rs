//! Opt-in, local-only regression for the reviewed 0.4.7 fixture.
//! Never run the game's binaries. The offline translator has no network client.
use droplingo_core::{Entry, Game};
use droplingo_desktop::jobs::{
    tasks::{Brain, Options, Workspace},
    Jobs,
};
use serde_json::Value;
use std::{
    collections::HashSet,
    fs,
    path::Path,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Mutex,
    },
    time::Instant,
};

#[derive(Default)]
struct Local {
    sent: Mutex<HashSet<String>>,
    batches: AtomicUsize,
    reviews: AtomicUsize,
}

impl Brain for Local {
    fn translate(
        &self,
        rows: &[Entry],
        _: &Value,
        _: &dyn Fn() -> bool,
    ) -> Result<Vec<String>, String> {
        self.batches.fetch_add(1, Ordering::Relaxed);
        let mut sent = self.sent.lock().unwrap();
        for e in rows {
            assert!(sent.insert(e.source.clone()), "translation requested twice");
        }
        // Keep the source's Ren'Py markup and all parameter names intact.
        Ok(rows.iter().map(|e| format!("译{}", e.source)).collect())
    }
    fn review(
        &self,
        _: &[Entry],
        _: &Value,
        drafts: &[String],
        _: &dyn Fn() -> bool,
    ) -> Result<Vec<String>, String> {
        self.reviews.fetch_add(1, Ordering::Relaxed);
        Ok(drafts.to_vec())
    }
}

fn copy_scripts(from: &Path, to: &Path) {
    fs::create_dir(to).unwrap();
    for file in fs::read_dir(from).unwrap() {
        let file = file.unwrap();
        let target = to.join(file.file_name());
        let kind = file.file_type().unwrap();
        if kind.is_dir() {
            copy_scripts(&file.path(), &target);
        } else if kind.is_file()
            && matches!(
                target.extension().and_then(|s| s.to_str()),
                Some("rpa" | "rpy" | "rpyc" | "rpym" | "rpymc")
            )
        {
            fs::copy(file.path(), target).unwrap();
        }
    }
}

fn stage_worker(root: &Path) {
    static STAGE: std::sync::Once = std::sync::Once::new();
    STAGE.call_once(|| copy_worker(root));
}

fn copy_worker(root: &Path) {
    // Cargo assigns a hashed location to each integration executable. Stage
    // the same trusted runtime used by the release, never a game-supplied one.
    let exe = std::env::current_exe().unwrap();
    let worker = exe.parent().unwrap().join("worker");
    fs::create_dir_all(&worker).unwrap();
    for item in fs::read_dir(root.join("worker")).unwrap() {
        let item = item.unwrap();
        if item.file_type().unwrap().is_file() {
            fs::copy(item.path(), worker.join(item.file_name())).unwrap();
        }
    }
}

#[test]
#[ignore = "requires the local, unmodified 0.4.7 fixture and prepared target/worker"]
fn offline_full_quality_resume() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
    stage_worker(&root);
    let source = root.join("v082-game/project");
    let tmp = root.join(format!("v082-probe-{}", std::process::id()));
    fs::create_dir(&tmp).unwrap();
    copy_scripts(&source.join("game"), &tmp.join("game"));
    fs::create_dir(tmp.join("renpy")).unwrap();
    for name in ["config.py", "parser.py", "vc_version.py"] {
        fs::copy(
            source.join("renpy").join(name),
            tmp.join("renpy").join(name),
        )
        .unwrap();
    }
    let clock = Instant::now();
    let w = Workspace::new(tmp.join("profile"), "offline", "fixture");
    let options = Options {
        mode: "quality".into(),
        review: true,
        concurrency: 1,
        ..Default::default()
    };
    let model = Local::default();
    let jobs = Jobs::default();
    let info = jobs.scan(&tmp).unwrap();
    let report = info.compatibility;
    println!("scan {:?} compiled={} occurrences={} unique={} excluded={} pending={} level={} estimates={:?}",clock.elapsed(),info.compiled,report.occurrences,report.unique,report.excluded.len(),info.count,report.level,report.estimates);
    assert_eq!(
        (
            info.compiled,
            report.occurrences,
            report.unique,
            report.excluded.len(),
            info.count
        ),
        (107, 61029, 46504, 14, 46490)
    );
    assert!(report.estimates.values().all(|e| e.problem.is_empty()));
    let mut paused = false;
    let early = jobs.run_task(&w, &model, options.clone(), false, |p| {
        if p.done >= 1000 && !paused {
            jobs.pause().unwrap();
            paused = true;
        }
    });
    assert!(
        paused && early.is_err(),
        "unexpected exit {:?}",
        early.err()
    );
    let done = jobs.tasks(&w).unwrap()[0].done;
    assert!(done >= 1000 && done < info.count);
    println!("paused {:?} done={}", clock.elapsed(), done);
    drop(jobs);
    let jobs = Jobs::default();
    assert!(!jobs.scan(&tmp).unwrap().installed);
    let mut mark = 0;
    let task = jobs
        .run_task(&w, &model, options, true, |p| {
            if p.done / 10000 > mark {
                mark = p.done / 10000;
                println!("resume {:?} done={}", clock.elapsed(), p.done);
            }
        })
        .unwrap();
    assert!(task.installed);
    assert_eq!(task.done, info.count);
    let sent = model.sent.lock().unwrap();
    let game = Game::open(&tmp).unwrap();
    let patch = game.read_patch().unwrap();
    assert_eq!(patch.translations.len(), info.count);
    assert_eq!(sent.len(), info.count);
    assert!(report
        .excluded
        .iter()
        .all(|s| !sent.contains(s) && !patch.translations.contains_key(s)));
    assert!(sent.iter().all(|s| patch.translations.contains_key(s)));
    println!(
        "published {:?} rows={} batches={} reviews={}",
        clock.elapsed(),
        sent.len(),
        model.batches.load(Ordering::Relaxed),
        model.reviews.load(Ordering::Relaxed)
    );
    jobs.uninstall().unwrap();
    assert!(!jobs.scan(&tmp).unwrap().installed);
    println!("uninstalled {:?}", clock.elapsed());
    // This is our own disposable copy. Avoid retaining another 2.3 GB archive.
    fs::remove_file(tmp.join("game/archive.rpa")).unwrap();
}

// No model client, credential store, network request or mutating task. Compare
// the same preflight before/after loading *only* the numeric study history.
#[test]
#[ignore = "requires the local 0.4.7 fixture and a completed, independently authorized study"]
fn offline_history_quote() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
    stage_worker(&root);
    let data = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap());
    let prefs: Value =
        serde_json::from_slice(&fs::read(data.join("DropLingo/settings.json")).unwrap()).unwrap();
    let profile = root.join(format!("v083-quote-{}", std::process::id()));
    fs::create_dir(&profile).unwrap();
    let w = Workspace::new(
        profile.clone(),
        prefs["baseUrl"].as_str().unwrap(),
        prefs["model"].as_str().unwrap(),
    );
    let jobs = Jobs::default();
    let opt = Options {
        mode: "quality".into(),
        review: true,
        concurrency: 2,
        ..Default::default()
    };
    assert_eq!(jobs.scan(&root.join("v083-live/copy")).unwrap().count, 294);
    let cold = jobs.forecast(&w, opt.clone(), false, false).unwrap();
    assert_eq!((cold.samples, cold.remaining), (0, 294));
    println!(
        "sample without history {}",
        serde_json::to_string(&cold).unwrap()
    );
    assert_eq!(
        jobs.scan(&root.join("v082-game/project")).unwrap().count,
        46490
    );
    let cold = jobs.forecast(&w, opt.clone(), false, true).unwrap();
    println!(
        "full without history {}",
        serde_json::to_string(&cold).unwrap()
    );
    fs::copy(
        root.join("v083-live/performance.sqlite3"),
        profile.join("performance.sqlite3"),
    )
    .unwrap();
    let warm = jobs.forecast(&w, opt, false, true).unwrap();
    assert_eq!((cold.remaining, warm.remaining), (46490, 46490));
    assert!(cold.samples == 0 && warm.samples > 0 && warm.current == 0);
    assert!(warm.cached.is_some() && warm.tokens != cold.tokens);
    assert!(!profile.join("workspaces").exists());
    println!(
        "full with history {}",
        serde_json::to_string(&warm).unwrap()
    );
}
