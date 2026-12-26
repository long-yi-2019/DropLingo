use super::*;
mod concurrent;
mod workflow;
use droplingo_core::{Entry, MockTranslator, CANCELLED};
use std::{
    fs,
    sync::atomic::{AtomicUsize, Ordering},
};

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("target")
            .join(format!(
                "任务 测试 {}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
        fs::create_dir_all(root.parent().unwrap()).unwrap();
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("game")).unwrap();
        let project = Self(root);
        let mut script = String::from("label start:\n");
        for i in (1..=25).chain([1]) {
            script.push_str(&format!("    \"Spoiler {i}\"\n"));
        }
        fs::write(project.script(), script).unwrap();
        fs::write(project.exe(), b"not a real executable").unwrap();
        project
    }

    fn exe(&self) -> PathBuf {
        self.0.join("星夜.exe")
    }
    fn script(&self) -> PathBuf {
        self.0.join("game/script.rpy")
    }
    fn patch(&self) -> PathBuf {
        self.0.join("game/zz_droplingo.rpy")
    }
    fn stage(&self) -> PathBuf {
        self.0.join("game/.droplingo-install.tmp")
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn dictionary() -> MockTranslator {
    MockTranslator(
        (1..=25)
            .map(|i| (format!("Spoiler {i}"), format!("台词 {i}")))
            .collect(),
    )
}

#[test]
fn scan_is_a_spoiler_free_summary_and_rejecting_a_new_game_unselects_the_old_one() {
    let jobs = Jobs::default();
    assert!(jobs.folder().is_err());
    let project = Project::new();
    let info = jobs.scan(&project.exe()).unwrap();
    assert_eq!(info.count, 25);
    assert_eq!(info.name, "星夜");
    assert_eq!(Path::new(&info.path), project.exe());
    assert!(!info.installed);
    assert!(!serde_json::to_string(&info).unwrap().contains("Spoiler"));
    assert_eq!(jobs.folder().unwrap(), project.0);
    let on_folder = jobs.scan(&project.0.join("game")).unwrap();
    assert_eq!(
        on_folder.name,
        project.0.file_name().unwrap().to_string_lossy()
    );
    assert_eq!(jobs.folder().unwrap(), project.0);
    let unsupported = Project::new();
    fs::remove_file(unsupported.script()).unwrap();
    fs::write(unsupported.0.join("game/script.rpyc"), b"compiled").unwrap();
    assert!(jobs
        .scan(&unsupported.0)
        .unwrap_err()
        .contains("script.rpyc"));
    assert!(jobs.folder().is_err());
    assert!(jobs.translate(&mut dictionary(), |_| {}).is_err());
    assert!(!project.patch().exists());
}

#[test]
fn broken_archive_prevents_paid_requests_even_if_loose_scripts_are_readable() {
    let jobs = Jobs::default();
    let project = Project::new();
    jobs.scan(&project.exe()).unwrap();
    let archive = project.0.join("game/data.rpa");
    fs::write(&archive, b"archive").unwrap();
    assert!(jobs.translate(&mut NeverContact, |_| {}).is_err());
    assert!(jobs.scan(&project.exe()).unwrap_err().contains("data.rpa"));
    assert_eq!(
        jobs.translate(&mut NeverContact, |_| {}).unwrap_err(),
        NO_GAME
    );
    assert!(jobs.cancel().is_err());
    assert!(!project.patch().exists());
    assert_eq!(fs::read(archive).unwrap(), b"archive");
}

#[test]
fn scan_reports_only_stage_and_file_counts_to_the_desktop() {
    let project = Project::new();
    let jobs = Jobs::default();
    let mut stages = vec![];
    let info = jobs
        .scan_with_progress(&project.exe(), |p| {
            assert!(p.done <= p.total);
            assert_eq!(
                serde_json::to_value(&p).unwrap(),
                serde_json::json!({"stage": p.stage, "done": p.done, "total": p.total})
            );
            stages.push(p.stage);
        })
        .unwrap();
    stages.dedup();
    assert_eq!(stages, ["archives", "scripts", "extract"]);
    let summary = serde_json::to_value(info).unwrap();
    assert_eq!(summary["archives"], 0);
    assert_eq!(summary["compiled"], 0);
    assert_eq!(summary["count"], 25);
    assert!(jobs.cancel().is_err());
}

#[test]
fn cancelled_scan_releases_the_job_without_selecting_even_an_installed_game() {
    let project = Project::new();
    let jobs = Jobs::default();
    jobs.scan(&project.exe()).unwrap();
    jobs.translate(&mut dictionary(), |_| {}).unwrap();
    let previous = fs::read(project.patch()).unwrap();
    for stop in ["archives", "scripts", "extract"] {
        let mut cancelled = false;
        let error = jobs
            .scan_with_progress(&project.exe(), |p| {
                assert!(!cancelled);
                if p.stage == stop && p.done == p.total {
                    assert!(jobs.scan(&project.exe()).is_err());
                    assert!(jobs.translate(&mut NeverContact, |_| {}).is_err());
                    assert!(jobs.uninstall().is_err());
                    std::thread::scope(|s| s.spawn(|| jobs.cancel()).join().unwrap()).unwrap();
                    cancelled = true;
                }
            })
            .unwrap_err();
        assert_eq!(error, "已取消扫描。");
        assert!(jobs.cancel().is_err());
        assert_eq!(jobs.uninstall().unwrap_err(), NO_GAME);
        assert_eq!(
            jobs.translate(&mut NeverContact, |_| {}).unwrap_err(),
            NO_GAME
        );
        assert_eq!(fs::read(project.patch()).unwrap(), previous);
        let retried = jobs.scan(&project.exe()).unwrap();
        assert!(retried.installed);
        assert_eq!(retried.count, 25);
    }
}

#[test]
fn reports_validated_unique_counts_then_installs_updates_and_uninstalls() {
    let project = Project::new();
    let original = fs::read(project.script()).unwrap();
    let jobs = Jobs::default();
    jobs.scan(&project.0).unwrap();
    let mut progress = vec![];
    let result = jobs
        .translate(&mut dictionary(), |p| {
            assert!(!project.patch().exists());
            let data = serde_json::to_value(&p).unwrap();
            progress.push((
                p.done,
                p.total,
                data["checking"].as_bool().unwrap_or_default(),
            ));
        })
        .unwrap();
    assert_eq!(
        progress,
        [
            (0, 25, true),
            (0, 25, false),
            (24, 25, false),
            (25, 25, true),
            (25, 25, false)
        ]
    );
    assert_eq!(result.count, 25);
    assert_eq!(Path::new(&result.patch), project.patch());
    assert!(jobs.scan(&project.exe()).unwrap().installed);
    let mut revised = dictionary();
    revised.0.insert("Spoiler 1".into(), "新版 1".into());
    jobs.translate(&mut revised, |_| {}).unwrap();
    assert!(fs::read_to_string(project.patch())
        .unwrap()
        .contains("新版 1"));
    jobs.uninstall().unwrap();
    assert!(!project.patch().exists());
    assert!(!jobs.scan(&project.0).unwrap().installed);
    assert_eq!(fs::read(project.script()).unwrap(), original);
}

#[test]
fn cancellation_between_batches_or_just_before_install_preserves_prior_patch_and_allows_retry() {
    let jobs = Jobs::default();
    let project = Project::new();
    jobs.scan(&project.exe()).unwrap();
    jobs.translate(&mut dictionary(), |_| {}).unwrap();
    let previous = fs::read(project.patch()).unwrap();
    for stop in [0, 24, 25] {
        let mut revised = dictionary();
        revised.0.insert("Spoiler 1".into(), "改写 1".into());
        let error = jobs
            .translate(&mut revised, |p| {
                assert!(p.done <= stop);
                if p.done == stop {
                    jobs.cancel().unwrap();
                }
            })
            .unwrap_err();
        assert_eq!(error, CANCELLED);
        assert_eq!(fs::read(project.patch()).unwrap(), previous);
        assert!(!project.stage().exists());
        assert!(jobs.cancel().is_err());
    }
    let mut bad = dictionary();
    bad.0.insert("Spoiler 25".into(), "破坏数字".into());
    let error = jobs.translate(&mut bad, |_| {}).unwrap_err();
    assert!(error.contains("数字"));
    assert_eq!(fs::read(project.patch()).unwrap(), previous);
    jobs.translate(&mut dictionary(), |_| {}).unwrap();
}

#[test]
fn a_running_job_excludes_scan_uninstall_and_other_translations_but_can_be_cancelled() {
    struct InFlight<'a>(&'a Jobs, &'a Project);
    impl Translator for InFlight<'_> {
        fn translate(&mut self, _batch: &[Entry]) -> Result<Vec<String>, String> {
            assert!(self.0.scan(&self.1.exe()).is_err());
            assert!(self.0.uninstall().is_err());
            assert!(self.0.translate(&mut dictionary(), |_| {}).is_err());
            std::thread::scope(|scope| scope.spawn(|| self.0.cancel()).join().unwrap()).unwrap();
            Err("timeout".into())
        }
    }
    let (current, other) = (Project::new(), Project::new());
    let jobs = Jobs::default();
    jobs.scan(&current.exe()).unwrap();
    let error = jobs
        .translate(&mut InFlight(&jobs, &other), |_| {})
        .unwrap_err();
    assert_eq!(error, CANCELLED);
    assert!(jobs.cancel().is_err());
    assert_eq!(jobs.folder().unwrap(), current.0);
    assert!(!current.patch().exists() && !other.patch().exists());
}

#[test]
fn a_recognized_patch_can_be_uninstalled_even_when_sources_become_unreadable() {
    let project = Project::new();
    let jobs = Jobs::default();
    jobs.scan(&project.0).unwrap();
    jobs.translate(&mut dictionary(), |_| {}).unwrap();
    fs::write(project.0.join("game/data.rpa"), b"archive").unwrap();
    let summary = jobs.scan(&project.exe()).unwrap();
    assert!(summary.installed);
    assert_eq!(summary.count, 0);
    assert!(summary
        .warnings
        .iter()
        .any(|warning| warning.contains("卸载") && warning.contains("data.rpa")));
    assert!(jobs
        .translate(&mut dictionary(), |_| panic!("No batch expected"))
        .is_err());
    jobs.uninstall().unwrap();
    assert!(!project.patch().exists());
}

struct NeverContact;
impl Translator for NeverContact {
    fn translate(&mut self, _: &[Entry]) -> Result<Vec<String>, String> {
        panic!("a changed or conflicted game must not send paid requests");
    }
}

#[test]
fn occupied_stage_prevents_api_calls_and_concurrent_removal() {
    let project = Project::new();
    let jobs = Jobs::default();
    jobs.scan(&project.0).unwrap();
    fs::write(project.stage(), "in progress").unwrap();
    assert!(jobs.translate(&mut NeverContact, |_| {}).is_err());
    assert_eq!(fs::read_to_string(project.stage()).unwrap(), "in progress");
    fs::remove_file(project.stage()).unwrap();
    jobs.translate(&mut dictionary(), |_| assert!(!project.stage().exists()))
        .unwrap();
    fs::write(project.stage(), "updating").unwrap();
    assert!(jobs.uninstall().is_err());
    assert_eq!(fs::read_to_string(project.stage()).unwrap(), "updating");
    assert!(project.patch().exists());
}

#[test]
fn read_only_installed_file_stops_before_contacting_the_service() {
    let project = Project::new();
    let jobs = Jobs::default();
    jobs.scan(&project.0).unwrap();
    jobs.translate(&mut dictionary(), |_| {}).unwrap();
    let old = fs::metadata(project.patch()).unwrap().permissions();
    let mut locked = old.clone();
    locked.set_readonly(true);
    fs::set_permissions(project.patch(), locked).unwrap();
    let mut requested = false;
    let result = jobs.translate(&mut dictionary(), |p| requested |= p.done > 0);
    fs::set_permissions(project.patch(), old).unwrap();
    assert!(!requested);
    assert!(result.is_err());
    assert!(!project.stage().exists());
}

fn update(project: &Project) {
    let other = Jobs::default();
    other.scan(&project.0).unwrap();
    let mut newer = dictionary();
    newer.0.insert("Spoiler 1".into(), "另一窗口版本 1".into());
    other.translate(&mut newer, |_| {}).unwrap();
}

#[test]
fn a_newer_valid_patch_blocks_older_windows_before_billing_and_uninstall() {
    let project = Project::new();
    let jobs = Jobs::default();
    jobs.scan(&project.0).unwrap();
    jobs.translate(&mut dictionary(), |_| {}).unwrap();
    jobs.scan(&project.exe()).unwrap();
    update(&project);
    let latest = fs::read(project.patch()).unwrap();
    assert!(jobs.uninstall().is_err());
    assert_eq!(fs::read(project.patch()).unwrap(), latest);
    assert!(jobs.translate(&mut NeverContact, |_| {}).is_err());
    assert!(!project.stage().exists());
    jobs.scan(&project.exe()).unwrap();
    jobs.uninstall().unwrap();
    assert!(!project.patch().exists());
}

#[test]
fn an_update_while_translating_cannot_be_overwritten_by_the_slow_job() {
    let project = Project::new();
    let jobs = Jobs::default();
    jobs.scan(&project.0).unwrap();
    jobs.translate(&mut dictionary(), |_| {}).unwrap();
    let error = jobs
        .translate(&mut dictionary(), |p| {
            if p.done == p.total {
                update(&project);
            }
        })
        .unwrap_err();
    assert!(error.contains("重新"));
    assert!(fs::read_to_string(project.patch())
        .unwrap()
        .contains("另一窗口版本 1"));
    assert!(!project.stage().exists());
    assert!(jobs.translate(&mut NeverContact, |_| {}).is_err());
}

#[test]
fn changed_sources_block_requests_and_publication_even_if_counts_match() {
    let jobs = Jobs::default();
    let project = Project::new();
    jobs.scan(&project.exe()).unwrap();
    let alter = || {
        let text = fs::read_to_string(project.script())
            .unwrap()
            .replace("Spoiler 25", "Changed 25");
        fs::write(project.script(), text).unwrap();
    };
    let error = jobs
        .translate(&mut dictionary(), |p| {
            if p.done == 25 {
                alter()
            }
        })
        .unwrap_err();
    assert!(error.contains("重新"));
    assert!(!project.patch().exists());
    assert!(jobs.translate(&mut NeverContact, |_| {}).is_err());
    jobs.scan(&project.0).unwrap();
    fs::write(project.patch(), "foreign").unwrap();
    assert!(jobs.translate(&mut NeverContact, |_| {}).is_err());
    assert!(jobs.uninstall().is_err());
    assert_eq!(fs::read_to_string(project.patch()).unwrap(), "foreign");
}

#[test]
fn compatibility_is_offline_detects_versions_and_does_not_guess_an_executable() {
    let j = Jobs::default();
    let p = Project::new();
    fs::create_dir(p.0.join("renpy")).unwrap();
    fs::write(
        p.0.join("renpy/vc_version.py"),
        "version = '8.6.2.26112614'\nraise RuntimeError('never execute')",
    )
    .unwrap();
    fs::write(
        p.0.join("game/options.rpy"),
        "define config.name = _(\"Night train\")\ndefine config.version = \"1.2a\"\n",
    )
    .unwrap();
    let value = serde_json::to_value(j.scan(&p.exe()).unwrap()).unwrap();
    assert_eq!(value["compatibility"]["engine"], "8.6.2.26112614");
    assert_eq!(value["compatibility"]["title"], "Night train");
    assert_eq!(value["compatibility"]["version"], "1.2a");
    assert_eq!(value["compatibility"]["level"], "ok");
    assert_eq!(value["compatibility"]["canLaunch"], true);
    fs::create_dir_all(p.0.join("game/tl/schinese")).unwrap();
    fs::write(
        p.0.join("game/tl/schinese/alt.rpy"),
        "translate schinese strings:\n    old \"Hi\"\n    new \"你好\"",
    )
    .unwrap();
    let scan = serde_json::to_value(j.scan(&p.0).unwrap()).unwrap();
    assert_eq!(scan["compatibility"]["level"], "warning");
    assert_eq!(scan["compatibility"]["canLaunch"], false);
    assert!(scan["compatibility"]["checks"].to_string().contains("中文"));
    fs::write(p.stage(), "other task").unwrap();
    let scan = serde_json::to_value(j.scan(&p.0).unwrap()).unwrap();
    assert_eq!(scan["compatibility"]["level"], "blocked");
    assert_eq!(fs::read_to_string(p.stage()).unwrap(), "other task");
    assert!(!p.patch().exists());
}

#[test]
fn compatibility_accepts_renpy_7_unicode_version_and_custom_styles() {
    let j = Jobs::default();
    let p = Project::new();
    fs::create_dir(p.0.join("renpy")).unwrap();
    fs::write(
        p.0.join("renpy/vc_version.py"),
        "version = u'7.8.7.25031702'",
    )
    .unwrap();
    fs::write(
        p.0.join("game/gui.rpy"),
        "define gui.text_font = \"custom.ttf\"\n",
    )
    .unwrap();
    let v = serde_json::to_value(j.scan(&p.0).unwrap()).unwrap();
    assert_eq!(v["compatibility"]["engine"], "7.8.7.25031702");
    assert!(v["compatibility"]["checks"].to_string().contains("覆盖"));
    assert!(j.launch_game().is_err());
}
