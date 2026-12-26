//! Local integration test. Prepare the two reviewed scripts with
//! test-real-games.py --prepare-only. Pass DROPLINGO_DICTIONARIES to replay
//! a previous run, otherwise use identity translation. No network client.
use droplingo_core::{Entry, Game, Kind};
use droplingo_desktop::{
    jobs::{
        tasks::{patches::ExportOptions, Brain, Options, Workspace},
        Jobs,
    },
    store::Store,
};
use serde_json::Value;
use std::{collections::BTreeMap, env, fs, path::Path, sync::Mutex};

type Dictionary = BTreeMap<String, String>;
struct Offline {
    dictionary: Dictionary,
    sent: Mutex<Vec<String>>,
}
impl Brain for Offline {
    fn translate(
        &self,
        batch: &[Entry],
        _: &Value,
        _: &dyn Fn() -> bool,
    ) -> Result<Vec<String>, String> {
        let mut sent = self.sent.lock().unwrap();
        Ok(batch
            .iter()
            .map(|row| {
                sent.push(row.source.clone());
                self.dictionary
                    .get(&row.source)
                    .unwrap_or(&row.source)
                    .clone()
            })
            .collect())
    }
    fn review(
        &self,
        _: &[Entry],
        _: &Value,
        drafts: &[String],
        _: &dyn Fn() -> bool,
    ) -> Result<Vec<String>, String> {
        Ok(drafts.to_vec())
    }
}

#[test]
#[ignore = "requires local test games prepared in target/v041-games"]
fn upgrade_reviewed_games() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
    let scratch = root.join(format!("v07-games-{}", std::process::id()));
    fs::create_dir(&scratch).unwrap();
    println!("output={}", scratch.canonicalize().unwrap().display());
    for game in ["ace", "question"] {
        let from = root.join("v041-games").join(game).join("game");
        let dest = scratch.join(game).join("game");
        fs::create_dir_all(&dest).unwrap();
        for name in ["script.rpy", "screens.rpy", "options.rpy", "gui.rpy"] {
            fs::copy(from.join(name), dest.join(name)).unwrap();
        }
        let scan = Game::open(&dest).unwrap().scan().unwrap();
        let source = dest.join("script.rpy");
        let original = fs::read_to_string(&source).unwrap();
        let mut lines: Vec<_> = original.lines().map(String::from).collect();
        let removed = scan
            .entries
            .iter()
            .find(|e| {
                e.file == "script.rpy"
                    && e.kind == Kind::Narration
                    && lines[e.line - 1].trim() == format!("\"{}\"", e.source)
                    && scan.entries.iter().filter(|r| r.source == e.source).count() == 1
            })
            .unwrap();
        let line = &mut lines[removed.line - 1];
        *line = line.replace(&removed.source, "Draft awaiting revision");
        fs::write(&source, lines.join("\n")).unwrap();

        let dictionary = env::var_os("DROPLINGO_DICTIONARIES")
            .map(|path| {
                let f = Path::new(&path).join(format!("{game}-new-1.json"));
                serde_json::from_slice::<Dictionary>(&fs::read(f).unwrap()).unwrap()
            })
            .unwrap_or_default();
        let client = Offline {
            dictionary,
            sent: Mutex::default(),
        };
        let jobs = Jobs::default();
        let w = Workspace::new(scratch.join(game), "offline", "fixture");
        let settings = Options {
            mode: "quality".into(),
            review: true,
            ..Options::default()
        };
        jobs.scan(&dest).unwrap();
        jobs.run_task(&w, &client, settings, false, |_| {}).unwrap();
        client.sent.lock().unwrap().clear();
        fs::write(&source, &original).unwrap();
        let info = jobs.scan(&dest).unwrap();
        assert!(info.installed);
        let id = &jobs.memory_sources(&w, "quality").unwrap()[0].id;
        let preview =
            serde_json::to_value(jobs.memory_preview(&w, "quality", id).unwrap()).unwrap();
        let options = serde_json::from_value(preview["options"].clone()).unwrap();
        let update = jobs.run_task(&w, &client, options, false, |_| {}).unwrap();
        let sent = client.sent.lock().unwrap();
        assert!(sent.contains(&removed.source));
        assert!(
            sent.len() <= 5,
            "expected only the revision and nearby context"
        );
        assert_eq!(update.reused + sent.len(), info.count);
        assert_eq!(preview["reusable"], update.reused);
        assert!(update.installed);
        assert_eq!(fs::read_to_string(source).unwrap(), original);
        let store = Store::open(&scratch.join(game), &dest, "quality").unwrap();
        let mut result = Dictionary::new();
        for i in (0..info.count).step_by(100) {
            for row in store.page("", "all", "", i, 100).unwrap().rows {
                result.insert(row.source, row.target);
            }
        }
        assert!(!result.contains_key("Draft awaiting revision"));
        if !client.dictionary.is_empty() {
            assert!(result == client.dictionary);
        }
        let package = scratch.join(format!("{game}.dlpatch"));
        jobs.export_package(
            &w,
            &package,
            ExportOptions {
                format: "dlpatch".into(),
                author: "Offline".into(),
                patch_version: "1.0".into(),
                terms: vec![],
            },
        )
        .unwrap();
        let player = scratch.join(format!("player-{game}"));
        let copy = player.join("game");
        fs::create_dir_all(&copy).unwrap();
        for name in ["script.rpy", "screens.rpy", "options.rpy", "gui.rpy"] {
            fs::copy(from.join(name), copy.join(name)).unwrap();
        }
        let fresh = Jobs::default();
        let offline = Workspace::new(player.join("profile"), "", "");
        fresh.scan(&copy).unwrap();
        let preview = fresh.preview_package(&package).unwrap();
        assert_eq!(preview.status, "exact");
        assert_eq!(preview.matched, info.count);
        fresh
            .install_package(&offline, &package, &preview.digest, false)
            .unwrap();
        let installed = Game::open(&copy)
            .unwrap()
            .read_patch()
            .unwrap()
            .translations;
        assert!(installed == result);
        fresh.uninstall_managed(&offline).unwrap();
        assert!(!copy.join("zz_droplingo.rpy").exists());
        println!(
            "{game}: {} exact, offline import, uninstall OK",
            installed.len()
        );
        fs::write(
            scratch.join(format!("{game}.json")),
            serde_json::to_vec(&installed).unwrap(),
        )
        .unwrap();
        jobs.uninstall().unwrap();
        assert!(!dest.join("zz_droplingo.rpy").exists());
        println!(
            "{game}: {} reused, {} translated, {} published",
            update.reused,
            sent.len(),
            info.count
        );
    }
}
