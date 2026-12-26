//! Opt-in, local-only installation and rendering regression. No API credentials.
//! The user-supplied scripts, translated dictionary and reports stay under target.
use droplingo_core::{validate, Game};
use droplingo_desktop::jobs::{
    tasks::{patches::ExportOptions, Workspace},
    Jobs,
};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::Path,
};

/// Exercise the shipping probe on the reported broken patch as a negative
/// control. Both runs execute only disposable copies under the same SDK.
#[test]
#[ignore = "requires the original and updated private 0.4.7 installations and a pinned SDK"]
fn gw085_before_after() {
    let dist = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dist");
    for (version, rows, corrected) in [
        ("GW-0.4.7-zh", 45_719, false),
        ("GW-0.4.7-zh-085", 46_104, true),
    ] {
        let game = Game::open(&dist.join(version).join("Game")).unwrap();
        let patch = game.directory().join("zz_droplingo.rpy");
        let data = fs::read(&patch).unwrap();
        let table = droplingo_core::parse_patch(std::str::from_utf8(&data).unwrap()).unwrap();
        assert_eq!(table.translations.len(), rows);
        let r = droplingo_desktop::replay::run(&game, &|| false).unwrap();
        assert!(fs::read(&patch).unwrap() == data);
        println!(
            "{version} layouts={} missing={} italic={} candidates={}",
            r.layouts,
            r.missing,
            r.italic,
            r.candidates.len()
        );
        assert!(r.complete && r.menu && r.input && r.opening && r.dialogue);
        if corrected {
            assert_eq!((r.missing, r.italic, r.candidates.len()), (0, 0, 0));
        } else {
            assert!(r.missing > 0 && !r.candidates.is_empty());
        }
    }
}
fn copy_tree(src: &Path, dst: &Path) {
    fs::create_dir(dst).unwrap();
    for item in fs::read_dir(src).unwrap() {
        let item = item.unwrap();
        let path = item.path();
        let to = dst.join(item.file_name());
        let ty = item.file_type().unwrap();
        if ty.is_dir() {
            if !matches!(item.file_name().to_str(), Some("saves" | "cache")) {
                copy_tree(&path, &to);
            }
        } else if ty.is_file()
            && matches!(
                path.extension().and_then(|v| v.to_str()),
                Some(
                    "rpy"
                        | "rpyc"
                        | "rpym"
                        | "rpymc"
                        | "rpa"
                        | "ttf"
                        | "ttc"
                        | "otf"
                        | "txt"
                        | "ogg"
                        | "mp3"
                        | "png"
                        | "webp"
                )
            )
        {
            fs::copy(path, to).unwrap();
        }
    }
}
#[test]
#[ignore = "private reviewed 0.4.7 fixture, matching offline dictionary, Windows AppContainer and pinned SDK"]
fn gw086_render_and_export() {
    render_and_export("0.8.6");
}

#[test]
#[ignore = "reviewed local fixture, previous offline translations, AppContainer and pinned SDK"]
fn gw087_repair_and_export() {
    render_and_export("0.8.7");
}

#[test]
#[ignore = "private 0.4.7, 158 reviewed display sites, AppContainer and pinned SDK"]
fn gw088_types_and_export() {
    render_and_export("0.8.8");
}

/// Join by source location, not example order. The reviewed 0.8.7 set is
/// independent of both the inference rules and the current number of findings.
fn check_types(old: &Path, state: &Value) {
    let checked = state["checked"].as_bool().unwrap();
    let count = |name: &str| state[name].as_u64().unwrap();
    assert!(
        state["skipped"].as_u64().unwrap_or(0) >= 64,
        "expected 40% safely classified display sites"
    );
    if checked {
        assert_eq!(
            count("sites"),
            [
                "covered",
                "ineffective",
                "missing",
                "unverified",
                "skipped",
                "risks"
            ]
            .iter()
            .map(|key| count(key))
            .sum::<u64>()
        );
    }
    let mut indexed = BTreeMap::new();
    for finding in state["findings"].as_array().unwrap() {
        let key = (
            finding["file"].as_str().unwrap(),
            finding["line"].as_u64().unwrap(),
        );
        assert!(indexed.insert(key, finding).is_none(), "duplicate {key:?}");
    }
    let csv = fs::read_to_string(old.join("动态位置分类.csv")).unwrap();
    let mut seen = BTreeSet::new();
    let (mut skipped, mut risks, mut mixed) = (0, 0, 0);
    let mut by_category = BTreeMap::new();
    for row in csv.lines().skip(1) {
        // Only the first four columns are fixed, comma-free fields. The
        // free-form rationale that follows is never used as classifier input.
        let mut cols = row.splitn(5, ',');
        let id = cols.next().unwrap().parse::<usize>().unwrap();
        let key = (
            cols.next().unwrap(),
            cols.next().unwrap().parse::<u64>().unwrap(),
        );
        let class = cols.next().unwrap();
        assert!(seen.insert(key), "duplicate baseline {key:?}");
        let f = indexed
            .get(&key)
            .unwrap_or_else(|| panic!("missing #{id} {key:?}"));
        let kind = f["kind"].as_str().unwrap();
        *by_category.entry((class, kind)).or_insert(0) += 1;
        if class == "数值与文案混合" {
            mixed += 1;
        }
        match kind {
            "skip" => {
                assert!(
                    matches!(class, "数值或计数" | "数值候选" | "玩家可命名值"),
                    "false exclusion #{id} {key:?}: {class}"
                );
                skipped += 1;
            }
            "risk" => risks += 1,
            "review" => (),
            _ => panic!("unrecognized finding kind {kind}"),
        }
        // Store limit, two damage popups with a MISS branch, and level-up text.
        if checked && matches!(id, 41 | 135 | 137 | 139) {
            assert_eq!(kind, "risk", "missed high-risk site #{id} {key:?}");
        }
    }
    assert_eq!((seen.len(), mixed), (158, 15));
    println!("checked={checked} old=158 skipped={skipped} risks={risks} reviewed={by_category:?}");
    assert!(skipped >= 64, "under 40% of the independently reviewed set");
}

fn compare_zip(old: &Path, new: &Path) {
    use droplingo_core::fonts::{PORTABLE_FONT, PORTABLE_LICENSE};
    let mut old =
        zip::ZipArchive::new(fs::File::open(old.join("GW-0.4.7-zh-087.zip")).unwrap()).unwrap();
    let mut new = zip::ZipArchive::new(fs::File::open(new).unwrap()).unwrap();
    assert_eq!((old.len(), new.len()), (4, 4));
    for name in [
        "game/zz_droplingo.rpy",
        &format!("game/{PORTABLE_FONT}"),
        &format!("game/{PORTABLE_LICENSE}"),
        "README.txt",
    ] {
        let mut previous = Vec::new();
        let mut current = Vec::new();
        old.by_name(name)
            .unwrap()
            .read_to_end(&mut previous)
            .unwrap();
        new.by_name(name)
            .unwrap()
            .read_to_end(&mut current)
            .unwrap();
        if name == "README.txt" {
            previous = String::from_utf8(previous)
                .unwrap()
                .replace("0.8.7", "0.8.8")
                .into_bytes();
        }
        assert!(previous == current, "export changed {name}");
    }
    println!("ZIP payload matches 0.8.7 with only the README version updated");
}

fn render_and_export(patch_version: &str) {
    let lookup = patch_version != "0.8.6";
    let types = patch_version == "0.8.8";
    let version = patch_version.replace('.', "");
    let base = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target")
        .canonicalize()
        .unwrap();
    let home = base.join("gw086");
    let old = base.parent().unwrap().join("dist/GW-0.4.7-zh-087");
    let bin = std::env::current_exe().unwrap();
    let worker = bin.parent().unwrap().join("worker");
    fs::create_dir_all(&worker).unwrap();
    for item in fs::read_dir(base.join("worker")).unwrap() {
        let item = item.unwrap();
        if item.file_type().unwrap().is_file() {
            fs::copy(item.path(), worker.join(item.file_name())).unwrap();
        }
    }
    let output = base.join(format!("gw{version}"));
    fs::create_dir_all(&output).unwrap();
    let run = output.join(format!("case-{}", std::process::id()));
    fs::create_dir(&run).unwrap();
    println!("case {run:?}");
    let temp = run.join("Game");
    fs::create_dir(&temp).unwrap();
    let src = base.join("v082-game/project");
    copy_tree(&src.join("game"), &temp.join("game"));
    fs::create_dir(temp.join("renpy")).unwrap();
    for item in ["config.py", "parser.py", "vc_version.py"] {
        fs::copy(src.join("renpy").join(item), temp.join("renpy").join(item)).unwrap();
    }
    let original = Game::open(&temp).unwrap();
    assert!(!original.installed().unwrap());
    let translations: BTreeMap<String, String> =
        serde_json::from_slice(&fs::read(home.join("combined.json")).unwrap()).unwrap();
    let scan = original.scan().unwrap();
    if types {
        assert_eq!(translations.len(), 46_490);
        let state = serde_json::to_value(scan.flow.translation_state(None)).unwrap();
        fs::write(
            run.join("scan-state.json"),
            serde_json::to_vec_pretty(&state).unwrap(),
        )
        .unwrap();
        assert_eq!(state["checked"], false);
        check_types(&old, &state);
    }
    assert_eq!(scan.supplemental, 385);
    assert_eq!(scan.supplemental_occurrences, 593);
    assert_eq!(scan.entries.len(), 60_987);
    assert_eq!(scan.flow.added, 386);
    assert_eq!(scan.flow.sites, scan.flow.resolved + scan.uncertain);
    assert!(!scan.flow.truncated);
    let baseline: BTreeMap<String, String> =
        serde_json::from_slice(&fs::read(base.join("gw085/combined.json")).unwrap()).unwrap();
    assert_eq!(baseline.len(), 46_104);
    for (key, value) in &baseline {
        assert_eq!(translations.get(key), Some(value));
    }
    let scanned: BTreeSet<_> = scan.entries.iter().map(|e| e.source.as_str()).collect();
    assert_eq!(scanned.len(), translations.len());
    for (list, n) in [("quests.json", 136), ("notices.json", 117)] {
        let keys: Vec<String> =
            serde_json::from_slice(&fs::read(home.join(list)).unwrap()).unwrap();
        assert_eq!(keys.len(), n);
        for key in keys {
            assert!(scanned.contains(key.as_str()));
            assert!(translations.contains_key(&key) && !baseline.contains_key(&key));
        }
    }
    assert_eq!(scan.excluded.len(), 14);
    assert_eq!(
        scan.original_unique - scan.excluded.len(),
        translations.len()
    );
    assert_eq!(scan.details.font_fallbacks.len(), 6);
    for entry in &scan.entries {
        validate(&entry.source, &translations[&entry.source]).unwrap();
    }
    println!(
        "scan {} positions, {} keys, {} supplementary, {} dynamic",
        scan.entries.len(),
        translations.len(),
        scan.supplemental,
        scan.uncertain
    );
    let mut style = droplingo_core::fonts::FontSettings::uniform("bundled");
    style.fallback = scan.details.font_fallbacks;
    original
        .install_styled_checked(&translations, &style, None)
        .unwrap();
    assert!(original.read_patch().unwrap().translations == translations);
    let jobs = Jobs::default();
    let workspace = Workspace::new(run.join("workspace"), "offline", "dictionary");
    let info = jobs.scan(&temp).unwrap();
    assert!(info.installed);
    let verified = if lookup {
        let state = info.compatibility.translation_state;
        fs::write(
            run.join("state.json"),
            serde_json::to_vec_pretty(&state).unwrap(),
        )
        .unwrap();
        println!(
            "pending={} raw={} mixed={} unknown={}",
            state.repairable, state.raw, state.mixed, state.unknown
        );
        assert_eq!(state.repairable, 1);
        if types {
            assert!(state.checked);
            check_types(&old, &serde_json::to_value(&state).unwrap());
        }
        let before = jobs.inspect_integrity(Some(&workspace), None).unwrap();
        assert_eq!(before.translation_state.repairable, 1);
        assert_eq!(
            before.translation_state.examples[0].after,
            "[name!t]：[description!t]"
        );
        let result = jobs.repair_lookups(&workspace, None).unwrap();
        let parsed = original.read_patch().unwrap();
        assert!(parsed.translations == translations);
        assert_eq!(parsed.lookups.len(), 1);
        assert!(parsed.lookups.contains("[name]: [description]"));
        assert_eq!(result.translation_state.repaired, 1);
        assert_eq!(result.translation_state.repairable, 0);
        assert_eq!(jobs.patch_state(&workspace).unwrap().backups.len(), 1);
        Some(result)
    } else {
        None
    };
    for format in ["zip", "dlpatch"] {
        let dest = run.join(format!("GW-0.4.7-zh-{version}.{format}"));
        jobs.export_package(
            &workspace,
            &dest,
            ExportOptions {
                author: "DropLingo".into(),
                patch_version: patch_version.into(),
                format: format.into(),
                terms: vec![],
            },
        )
        .unwrap();
        if format == "dlpatch" {
            assert_eq!(
                jobs.preview_package(&dest).unwrap().matched,
                translations.len()
            );
        } else if types {
            compare_zip(&old, &dest);
        }
    }
    let result =
        verified.unwrap_or_else(|| jobs.inspect_integrity(Some(&workspace), None).unwrap());
    let data = serde_json::to_string_pretty(&result).unwrap();
    println!(
        "layouts={:?} missing={} repaired={}",
        result.playback.as_ref().map(|v| v.layouts),
        result.missing_keys,
        result.translation_state.repaired
    );
    fs::write(run.join("result.json"), data).unwrap();
    if types {
        assert!(result.translation_state.checked);
        check_types(
            &old,
            &serde_json::to_value(&result.translation_state).unwrap(),
        );
    }
    assert_eq!(result.missing_keys, 0);
    let r = result.playback.unwrap();
    assert!(r.complete && r.menu && r.input && r.dialogue && r.opening && r.layouts > 15);
    assert_eq!((r.missing, r.italic), (0, 0));
    assert_eq!(result.unmatched, 0);
    jobs.uninstall_managed(&workspace).unwrap();
    assert!(!original.installed().unwrap());
    fs::remove_file(temp.join("game/archive.rpa")).unwrap();
}
