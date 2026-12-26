//! Opt-in, local-only installation and rendering regression. No API credentials.
//! The user-supplied scripts, translated dictionary and reports stay under target.
use droplingo_core::{validate, Game};
use droplingo_desktop::jobs::{
    tasks::{patches::ExportOptions, Workspace},
    Jobs,
};
use serde_json::Value;
use sha2::{Digest, Sha256};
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

#[test]
#[ignore = "private 0.4.7, reviewed display sites, 0.8.8 portable package, AppContainer and pinned SDK"]
fn gw090_native_and_restore() {
    render_and_export("0.9.0");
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
    // The original 158 labels included 18 GetTooltip() consumers. Keep
    // their exact source positions pinned even after they leave findings.
    let tooltip_lines = [
        889, 1146, 1379, 1603, 1857, 2156, 2336, 2541, 2741, 2926, 3103, 3299, 3463, 3572, 3684,
        3797, 3991, 4132,
    ];
    let mut tooltips = BTreeSet::new();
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
        if (4..=21).contains(&id) {
            assert_eq!(key, ("day_time.rpyc", tooltip_lines[id - 4]));
            assert_eq!(class, "其他动态值");
            assert!(tooltips.insert(id));
            assert!(!indexed.contains_key(&key), "unresolved tooltip #{id}");
            continue;
        }
        let f = indexed
            .get(&key)
            .unwrap_or_else(|| panic!("missing #{id} {key:?}"));
        let kind = f["kind"].as_str().unwrap();
        if class == "玩家可命名值" {
            assert_eq!(kind, "skip", "player input #{id} must stay protected");
        }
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
    assert_eq!((seen.len(), mixed, tooltips.len()), (158, 15, 18));
    // The rank enum was added separately after the original manual review.
    assert_eq!(indexed[&("day_time.rpyc", 5039)]["kind"], "review");
    assert_eq!(indexed.len(), seen.len() - tooltips.len() + 1);
    // A dropped site must not masquerade as a resolved lookup. Before
    // tooltip propagation there were 449 sites, 289 lookups and 75 reviews.
    assert_eq!(count("sites"), 449);
    assert_eq!(count("lookup"), 289 + 18);
    assert_eq!(count("unverified"), 75 - 18);
    if checked {
        // One unchanged numeric damage string is still classified as missing.
        assert_eq!(count("missing"), 1);
        assert_eq!(count("covered"), count("lookup") - 1 + count("repaired"));
    }
    println!("checked={checked} old=158 skipped={skipped} risks={risks} reviewed={by_category:?}");
    assert_eq!((skipped, risks), (67, 17));
}

fn compare_zip(dist: &Path, new: &Path, version: &str) {
    use droplingo_core::fonts::{PORTABLE_FONT, PORTABLE_LICENSE};
    let prior = if version == "0.9.0" { "0.8.8" } else { "0.8.7" };
    let name = format!("GW-0.4.7-zh-{}", prior.replace('.', ""));
    let baseline = dist.join(&name).join(format!("{name}.zip"));
    let mut old = zip::ZipArchive::new(fs::File::open(baseline).unwrap()).unwrap();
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
        if version == "0.9.0" && name == "game/zz_droplingo.rpy" {
            let parse = |data: &[u8]| {
                droplingo_core::parse_patch(std::str::from_utf8(data).unwrap()).unwrap()
            };
            let before = parse(&previous);
            let after = parse(&current);
            assert_eq!(before.translations.len(), 46_490);
            assert_eq!(after.translations.len(), 46_429);
            assert!(after
                .translations
                .iter()
                .all(|(k, v)| before.translations.get(k) == Some(v)));
            assert_eq!(before.lookups, after.lookups);
            assert_eq!(before.settings, after.settings);
            continue;
        }
        if name == "README.txt" {
            previous = String::from_utf8(previous)
                .unwrap()
                .replace(prior, version)
                .replace(
                    "46490 条",
                    if version == "0.9.0" {
                        "46429 条"
                    } else {
                        "46490 条"
                    },
                )
                .into_bytes();
        }
        assert!(previous == current, "export changed {name}");
    }
    println!("Verified ZIP translations, font, license and README against {prior}");
}

fn render_and_export(patch_version: &str) {
    let lookup = patch_version != "0.8.6";
    let restore = patch_version == "0.9.0";
    let types = restore || patch_version == "0.8.8";
    let version = patch_version.replace('.', "");
    let base = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target")
        .canonicalize()
        .unwrap();
    let home = base.join("gw086");
    let dist = base.parent().unwrap().join("dist");
    let old = dist.join("GW-0.4.7-zh-087");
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
    let mut translations: BTreeMap<String, String> =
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
    assert_eq!(scan.entries.len(), if restore { 60_872 } else { 60_987 });
    assert_eq!(scan.flow.added, 386);
    assert_eq!(scan.flow.resolved, 288 + 18);
    assert_eq!(scan.uncertain, 65 - 18);
    assert_eq!(scan.flow.sites, scan.flow.resolved + scan.uncertain);
    assert!(!scan.flow.truncated);
    let baseline: BTreeMap<String, String> =
        serde_json::from_slice(&fs::read(base.join("gw085/combined.json")).unwrap()).unwrap();
    assert_eq!(baseline.len(), 46_104);
    for (key, value) in &baseline {
        assert_eq!(translations.get(key), Some(value));
    }
    let scanned: BTreeSet<_> = scan.entries.iter().map(|e| e.source.as_str()).collect();
    if restore {
        // Incremental context stamps resolve menu choices via branch - 1.
        // Filtering native translation keys must also renumber these heads.
        assert_eq!(scan.scenes.len(), scan.entries.len());
        let mut heads = BTreeSet::new();
        let mut unlinked = 0;
        for (i, scene) in scan.scenes.iter().enumerate() {
            if scene.branch == 0 {
                assert_eq!(scan.entries[i].kind, droplingo_core::Kind::Interface);
                unlinked += 1;
            } else if heads.insert(scene.branch) {
                assert_eq!(scene.branch, i + 1, "stale branch at entry {i}");
            }
        }
        assert_eq!(unlinked, scan.flow.added);
        assert_eq!(heads.len(), 1_246);
        println!(
            "Verified {} branch heads and {unlinked} supplemental entries",
            heads.len()
        );

        // The sorted list of reviewed screen settings is private. Pin the
        // exact set to catch losing even one story key to a future filter.
        let removed: Vec<_> = translations
            .keys()
            .map(String::as_str)
            .filter(|key| !scanned.contains(key))
            .collect();
        assert_eq!(removed.len(), 61);
        assert_eq!(
            format!("{:x}", Sha256::digest(removed.join("\n").as_bytes())),
            "c2b7e2c9790428d8d06d1d78df6c23db92b886ff7e1452e5fc3da67221775b41"
        );
        translations.retain(|k, _| scanned.contains(k.as_str()));
        assert_eq!(translations.len(), 46_429);
        assert!(!scan.excluded.iter().any(|s| s == "skip"));
    }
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
    assert_eq!(scan.excluded.len(), if restore { 13 } else { 14 });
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
    if restore {
        // This title has Spanish resources, and the installed DropLingo
        // patch is Chinese. Neither should be counted as native Chinese.
        let compatibility = serde_json::to_value(&info.compatibility).unwrap();
        assert_eq!(compatibility["nativeChinese"]["status"], "none");
    }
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
            compare_zip(&dist, &dest, patch_version);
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
    if restore {
        let backup = jobs.patch_state(&workspace).unwrap().backups.remove(0);
        assert!(backup.compatible);
        assert_eq!(backup.count, translations.len());
        jobs.restore_patch(&workspace, &backup.id).unwrap();
        let previous = original.read_patch().unwrap();
        assert!(previous.translations == translations);
        assert!(previous.lookups.is_empty());
        let prior = dist.join("GW-0.4.7-zh-088/GW-0.4.7-zh-088.dlpatch");
        let preview = jobs.preview_package(&prior).unwrap();
        println!(
            "0.8.8 import: {} of {} matched, {} in archive",
            preview.matched, preview.total, preview.translations
        );
        assert_eq!(preview.status, "partial");
        assert_eq!(preview.translations, 46_490);
        assert_eq!(preview.total, translations.len());
        assert_eq!(preview.matched, 45_464);
        jobs.install_package(&workspace, &prior, &preview.digest, true)
            .unwrap();
        let legacy = original.read_patch().unwrap();
        assert_eq!(legacy.translations.len(), preview.matched);
        assert!(legacy
            .translations
            .iter()
            .all(|(k, v)| translations.get(k) == Some(v)));
        // The older context stamps differ for a further 965 keys. Keep the
        // strict import check even though an offline dictionary is available.
        let withheld: Vec<_> = translations
            .keys()
            .filter(|k| !legacy.translations.contains_key(*k))
            .map(String::as_str)
            .collect();
        assert_eq!(withheld.len(), 965);
        assert_eq!(
            format!("{:x}", Sha256::digest(withheld.join("\n").as_bytes())),
            "f82a99e5fb02b1be207c5a959c13a4941a81e601493437156e4a1e6841723426"
        );
        assert!(legacy.lookups.contains("[name]: [description]"));
        let package = run.join(format!("GW-0.4.7-zh-{version}.dlpatch"));
        let preview = jobs.preview_package(&package).unwrap();
        assert_eq!(preview.status, "exact");
        jobs.install_package(&workspace, &package, &preview.digest, false)
            .unwrap();
        let imported = original.read_patch().unwrap();
        assert!(imported.translations == translations);
        assert_eq!(imported.lookups.len(), 1);
        assert!(imported.lookups.contains("[name]: [description]"));
        println!("Restored local backup, verified partial legacy import and complete new package");
    }
    jobs.uninstall_managed(&workspace).unwrap();
    assert!(!original.installed().unwrap());
    if restore {
        let clean = jobs.scan(&temp).unwrap();
        assert!(!clean.installed);
        let compatibility = serde_json::to_value(&clean.compatibility).unwrap();
        assert_eq!(compatibility["nativeChinese"]["status"], "none");
    }
    fs::remove_file(temp.join("game/archive.rpa")).unwrap();
}
