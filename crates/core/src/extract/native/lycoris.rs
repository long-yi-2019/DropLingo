//! Developer-only fixtures. Never expose reference translations to the translator.
use super::*;
use crate::{extract::Collector, Scene};
use serde_json::{json, Value};

#[test]
fn repeated_lines_match_their_own_ids_even_when_native_order_is_reversed() {
    let mut c = Collector::new(&|| false);
    c.scan(
        "script.rpy",
        r#"label dawn:
    a "Yes." id sunrise
label dusk:
    a "Yes." id sunset
    "Unknown" id absent
screen nav():
    textbutton "Open" action NullAction()
"#,
        false,
    )
    .unwrap();
    c.scan(
        "tl/chinese/script.rpy",
        r#"translate chinese sunset:
    a "没错。"
translate chinese sunrise:
    a "嗯。"
translate chinese strings:
    old "Open"
    new "打开"
translate schinese absent:
    "另一个语言包"
"#,
        true,
    )
    .unwrap();
    let refs = std::mem::take(&mut c.native);
    let (entries, scenes) = c.finish().unwrap();
    let pairs = align(refs, &entries, &scenes, &HashSet::new()).unwrap();
    assert_eq!(pairs.len(), 3);
    assert_eq!(pairs[0]["target"], "嗯。");
    assert_eq!(pairs[1]["target"], "没错。");
    assert_eq!(pairs[2]["id"], 3);
    assert_eq!(pairs[2]["target"], "打开");
    assert_ne!(pairs[1]["scene"], pairs[0]["scene"]);
}

#[test]
fn ambiguous_reference_is_rejected() {
    let mut c = Collector::new(&|| false);
    c.scan(
        "tl/chinese/data.rpy",
        "translate chinese strings:\n    old 'Y'\n    new '是'\n    old 'Y'\n    new '好'\n",
        true,
    )
    .unwrap();
    assert!(align(c.native, &[], &[], &HashSet::new()).is_err());
}

fn align(
    mut refs: Survey,
    entries: &[Entry],
    scenes: &[Scene],
    excluded: &HashSet<String>,
) -> Result<Vec<Value>, String> {
    if refs.limited || refs.ambiguous || entries.len() != scenes.len() {
        return Err("Incomplete or ambiguous alignment".into());
    }
    let zh = refs
        .locales
        .remove("chinese")
        .ok_or("Missing reference locale")?;
    let ids: HashMap<_, _> = refs
        .original
        .into_iter()
        .map(|(key, index)| (index, key))
        .collect();
    let mut pairs = Vec::new();
    for (i, (e, scene)) in entries.iter().zip(scenes).enumerate() {
        if excluded.contains(&e.source) {
            continue;
        }
        let target = if matches!(e.kind, Kind::Dialogue | Kind::Narration) {
            ids.get(&i).and_then(|key| zh.story.get(key))
        } else {
            zh.strings.get(&e.source)
        };
        if let Some(target) = target.filter(|v| !v.trim().is_empty()) {
            pairs.push(json!({"id":i,"scene":scene.name,"branch":scene.branch,"kind":format!("{:?}",e.kind),"speaker":e.speaker,"source":e.source,"target":target}));
        }
    }
    Ok(pairs)
}

#[test]
#[ignore = "Private Lycoris 1.0 fixture and AppContainer. Exports only into ignored target/."]
fn export_lycoris() {
    use crate::{rpyc::Decompiler, Game};
    use std::{fs, path::Path};
    let target = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target")
        .canonicalize()
        .unwrap();
    let game = target.join("lycoris-v088/LycorisRadiata-1.0-pc/game");
    let out = target.join("release-check");
    fs::create_dir_all(&out).unwrap();
    let original = Game::open(&game).unwrap().scan().unwrap();
    assert_eq!(original.native_chinese.story_matched, 1590);
    assert_eq!(original.entries.len(), 1727);
    assert_eq!(original.excluded.len(), 11);
    let mut c = Collector::new(&|| false);
    let mut decoder = Decompiler::default();
    let mut source = BTreeMap::new();
    for folder in ["", "tl/chinese"] {
        let files: BTreeMap<_, _> = fs::read_dir(game.join(folder))
            .unwrap()
            .map(|f| f.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "rpyc"))
            .map(|p| (p.file_name().unwrap().to_owned(), p))
            .collect();
        assert_eq!(files.len(), 6);
        for (_, path) in files {
            assert!(path.symlink_metadata().unwrap().is_file());
            let rel = path
                .strip_prefix(&game)
                .unwrap()
                .to_str()
                .unwrap()
                .replace('\\', "/");
            let script = decoder
                .decode(&fs::read(&path).unwrap(), &|| false)
                .unwrap()
                .source;
            c.scan(&rel, &script, !folder.is_empty()).unwrap();
            if folder.is_empty() {
                source.insert(
                    path.with_extension("rpy").file_name().unwrap().to_owned(),
                    script,
                );
            }
        }
    }
    let refs = std::mem::take(&mut c.native);
    let (entries, scenes) = c.finish().unwrap();
    let excluded: HashSet<_> = original.excluded.iter().cloned().collect();
    assert!(entries
        .iter()
        .filter(|e| !excluded.contains(&e.source))
        .eq(original.entries.iter()));
    let pairs = align(refs, &entries, &scenes, &excluded).unwrap();
    let story = pairs
        .iter()
        .filter(|p| p["kind"] == "Dialogue" || p["kind"] == "Narration")
        .count();
    assert_eq!(story, 1590);

    // Reproduce only the protected original keys, never copy a native translation table.
    let mut table = String::from("translate None strings:\n");
    for key in &original.excluded {
        let quoted = serde_json::to_string(key).unwrap();
        table.push_str(&format!("    old {quoted}\n    new {quoted}\n"));
    }
    let staging = out.join(format!("ly-stage-{}", std::process::id()));
    let dir = staging.join("game");
    fs::create_dir(&staging).unwrap();
    fs::create_dir(&dir).unwrap();
    for (name, text) in source {
        fs::write(dir.join(name), text).unwrap();
    }
    fs::write(dir.join("zz_exclusions.rpy"), table).unwrap();
    let copy = Game::open(&dir).unwrap().scan().unwrap();
    assert_eq!(copy.native_chinese.status, "none");
    assert_eq!(copy.excluded, original.excluded);
    assert_eq!(copy.scenes, original.scenes);
    assert_eq!(copy.entries.len(), original.entries.len());
    for (mut e, f) in original.entries.into_iter().zip(copy.entries) {
        e.file = e.file.trim_end_matches('c').to_owned();
        assert!(e == f, "Mismatch at {}", e.line);
    }
    let bytes = serde_json::to_vec(&pairs).unwrap();
    let dest = out.join("ly-source");
    let data = out.join("ly-pairs.json");
    if dest.exists() || data.exists() {
        assert!(
            fs::read(&data).is_ok_and(|v| v == bytes),
            "Different prior reference"
        );
        let old = Game::open(&dest).unwrap().scan().unwrap();
        assert!(
            old.native_chinese.status == "none"
                && old.scenes == copy.scenes
                && old.entries.len() == 1727
        );
        for file in fs::read_dir(&dir).unwrap() {
            let f = file.unwrap();
            assert!(
                fs::read(f.path()).unwrap()
                    == fs::read(dest.join("game").join(f.file_name())).unwrap()
            );
        }
        fs::remove_dir_all(staging).unwrap();
    } else {
        fs::rename(staging, dest).unwrap();
        fs::write(data, bytes).unwrap();
    }
    println!(
        "Verified 1727 source occurrences, {story} story and {} string pairs",
        pairs.len() - story
    );
}
