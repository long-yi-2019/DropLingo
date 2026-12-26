use super::*;
use std::io::{Cursor, Write};
use zip::{write::SimpleFileOptions, ZipWriter};

fn sample() -> archive::Data {
    let path = Temp::new("dlpatch");
    let mut story = Story::new(3);
    let unchanged = story.entries[0].source.clone();
    story.map.insert(unchanged.clone(), unchanged);
    write_patch(&path.0, &metadata(), &story.source(), &story.map, &[]).unwrap();
    let original = read_patch(&path.0, &story.source(), "1.0").unwrap();
    assert_eq!(original.translations, story.map);
    archive::read(&path.0).unwrap()
}

#[test]
fn shares_no_sources_paths_or_terms_by_default() {
    let data = sample();
    assert!(data.terms.is_none());
    for bytes in [&data.manifest, &data.rows] {
        let text = std::str::from_utf8(bytes).unwrap();
        assert!(!text.contains("Final train"));
        assert!(!text.contains("never_share_this"));
    }
    let manifest: Manifest = serde_json::from_slice(&data.manifest).unwrap();
    assert_eq!(manifest.language, "zh-CN");
    assert_eq!(manifest.translations, 3);
    assert_eq!(manifest.fingerprint, Story::new(3).fingerprint);
}

#[test]
fn refuses_unknown_paths_scripts_fonts_and_surplus_entries() {
    let data = sample();
    for name in [
        "../outside",
        "C:/test.txt",
        "a\\b",
        "game/zz_droplingo.rpy",
        "face.ttf",
        "MANIFEST.JSON",
        "terms.json:stream",
    ] {
        let path = Temp::new("dlpatch");
        archive::export(
            &path.0,
            "dlpatch",
            &[
                ("manifest.json", &data.manifest),
                ("translations.jsonl", &data.rows),
                (name, b"untrusted"),
            ],
        )
        .unwrap();
        assert!(
            inspect(&path.0).is_err(),
            "unexpected file accepted: {name}"
        );
    }
    let many = Temp::new("dlpatch");
    archive::export(
        &many.0,
        "dlpatch",
        &[
            ("manifest.json", &data.manifest),
            ("translations.jsonl", &data.rows),
            ("extra", b""),
            ("extra2", b""),
        ],
    )
    .unwrap();
    assert!(archive::read(&many.0).is_err());
}

#[test]
fn rejects_duplicate_local_names_divergent_headers_and_links() {
    let data = sample();
    let path = Temp::new("dlpatch");
    let mut linked = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default();
    linked.start_file("manifest.json", options).unwrap();
    linked.write_all(&data.manifest).unwrap();
    linked
        .add_symlink("translations.jsonl", "outside", options)
        .unwrap();
    fs::write(&path.0, linked.finish().unwrap().into_inner()).unwrap();
    assert!(archive::read(&path.0).is_err());

    let duplicated = Temp::new("dlpatch");
    archive::export(
        &duplicated.0,
        "dlpatch",
        &[
            ("manifest.json", &data.manifest),
            ("translations.jsonl", &data.rows),
            ("manifesz.json", &data.manifest),
        ],
    )
    .unwrap();
    let mut bytes = fs::read(&duplicated.0).unwrap();
    for _ in 0..2 {
        let index = bytes
            .windows(13)
            .position(|name| name == b"manifesz.json")
            .unwrap();
        bytes[index + 7] = b't';
        fs::write(&duplicated.0, &bytes).unwrap();
        assert!(archive::read(&duplicated.0).is_err());
    }
}

#[test]
fn rejects_oversized_files_and_extra_data_after_the_archive() {
    let data = sample();
    let path = Temp::new("dlpatch");
    archive::export(
        &path.0,
        "dlpatch",
        &[
            ("manifest.json", &vec![b' '; 8193]),
            ("translations.jsonl", &data.rows),
        ],
    )
    .unwrap();
    assert!(archive::read(&path.0).is_err());
    let whole = Temp::new("dlpatch");
    fs::File::create_new(&whole.0)
        .unwrap()
        .set_len((128 << 20) + 1)
        .unwrap();
    assert!(archive::read(&whole.0).is_err());
    let appended = Temp::new("dlpatch");
    archive::write(&appended.0, &data.manifest, &data.rows, &[]).unwrap();
    fs::OpenOptions::new()
        .append(true)
        .open(&appended.0)
        .unwrap()
        .write_all(b"other payload")
        .unwrap();
    assert!(inspect(&appended.0).is_err());
}

#[test]
fn checks_payload_hashes_and_counts_before_a_game_is_selected() {
    let data = sample();
    let mut manifest: Manifest = serde_json::from_slice(&data.manifest).unwrap();
    for (field, value) in [
        ("format", serde_json::json!(17)),
        ("language", serde_json::json!("en-US")),
        ("translations", serde_json::json!(4)),
        ("translations", serde_json::json!(500_001)),
        ("translationsSha256", serde_json::json!("0".repeat(64))),
        ("termsSha256", serde_json::json!(digest(b"[]"))),
        ("script", serde_json::json!("arbitrary")),
    ] {
        let mut changed = serde_json::to_value(&manifest).unwrap();
        changed[field] = value;
        let path = Temp::new("dlpatch");
        archive::write(
            &path.0,
            &serde_json::to_vec(&changed).unwrap(),
            &data.rows,
            &[],
        )
        .unwrap();
        assert!(inspect(&path.0).is_err(), "accepted changed {field}");
    }
    let path = Temp::new("dlpatch");
    manifest.terms_sha256 = Some(digest(b"[]"));
    archive::write(
        &path.0,
        &serde_json::to_vec(&manifest).unwrap(),
        &data.rows,
        b"[ ]",
    )
    .unwrap();
    assert!(inspect(&path.0).is_err());
}

#[test]
fn recomputing_the_checksum_does_not_allow_unsafe_translations_or_duplicate_keys() {
    let data = sample();
    let mut manifest: Manifest = serde_json::from_slice(&data.manifest).unwrap();
    let story = Story::new(3);
    for attack in [
        "duplicate",
        "missing",
        "invalid",
        "script",
        "blank",
        "controls",
        "wrong stamp",
    ] {
        let mut rows: Vec<serde_json::Value> = serde_json::Deserializer::from_slice(&data.rows)
            .into_iter()
            .map(Result::unwrap)
            .collect();
        match attack {
            "duplicate" => rows[1] = rows[0].clone(),
            "missing" => {
                rows[0].as_object_mut().unwrap().remove("target");
            }
            "invalid" => rows[1]["target"] = serde_json::json!("末班车 1 [unsafe]"),
            "script" => rows[1]["script"] = serde_json::json!("arbitrary data"),
            "blank" => rows[1]["target"] = serde_json::json!(""),
            "controls" => rows[1]["target"] = serde_json::json!("末班车 1 [name]{foo}"),
            "wrong stamp" => rows[1]["stamp"] = serde_json::json!(story.stamps[2]),
            _ => unreachable!(),
        }
        let rows = rows
            .iter()
            .map(|r| r.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        manifest.translations_sha256 = digest(rows.as_bytes());
        let path = Temp::new("dlpatch");
        archive::write(
            &path.0,
            &serde_json::to_vec(&manifest).unwrap(),
            rows.as_bytes(),
            &[],
        )
        .unwrap();
        assert!(
            read_patch(&path.0, &story.source(), "1.0").is_err(),
            "accepted {attack}"
        );
    }
}
