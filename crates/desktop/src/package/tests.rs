use super::*;
use droplingo_core::{
    fonts::{self, FontSettings},
    Kind,
};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

mod validation;

struct Temp(PathBuf);

impl Temp {
    fn new(ext: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        Self(std::env::temp_dir().join(format!(
            "droplingo-package-{}-{}.{ext}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )))
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn metadata() -> Metadata {
    Metadata {
        game_name: "夜间列车".into(),
        game_version: "1.0".into(),
        author: "翻译组".into(),
        patch_version: "2.0".into(),
    }
}

struct Story {
    fingerprint: String,
    entries: Vec<Entry>,
    unique: Vec<usize>,
    stamps: Vec<String>,
    map: BTreeMap<String, String>,
}

impl Story {
    fn new(count: usize) -> Self {
        let mut entries = Vec::new();
        let mut stamps = Vec::new();
        let mut map = BTreeMap::new();
        for id in 0..count {
            let source = format!("Final train {id} for the night, [name].");
            map.insert(source.clone(), format!("今晚的末班车 {id}，[name]。"));
            stamps.push(format!("text:{:x}", Sha256::digest(id.to_le_bytes())));
            entries.push(Entry {
                source,
                file: "never_share_this.rpy".into(),
                line: id + 1,
                kind: Kind::Narration,
                speaker: None,
            });
        }
        Self {
            fingerprint: "a".repeat(64),
            entries,
            stamps,
            map,
            unique: (0..count).collect(),
        }
    }

    fn source(&self) -> Source<'_> {
        Source {
            entries: &self.entries,
            fingerprint: &self.fingerprint,
            unique: &self.unique,
            stamps: &self.stamps,
        }
    }
}

#[test]
fn reads_package_metadata_and_restores_validated_local_translations() {
    let path = Temp::new("dlpatch");
    let story = Story::new(4);
    let terms = [Term {
        source: "train".into(),
        target: "列车".into(),
        kind: "term".into(),
        ..Term::default()
    }];
    write_patch(&path.0, &metadata(), &story.source(), &story.map, &terms).unwrap();
    assert_eq!(inspect(&path.0).unwrap(), metadata());
    let package = read_patch(&path.0, &story.source(), "1.0").unwrap();
    assert_eq!(package.preview.status, "exact");
    assert_eq!(package.preview.matched, 4);
    assert_eq!(package.preview.terms, 1);
    assert_eq!(package.translations, story.map);
    assert_eq!(package.terms, terms);
}

#[test]
fn matches_versions_and_only_returns_context_stable_lines() {
    let path = Temp::new("dlpatch");
    let mut story = Story::new(5);
    write_patch(&path.0, &metadata(), &story.source(), &story.map, &[]).unwrap();
    let exact = read_patch(&path.0, &story.source(), "1.0").unwrap();
    let other = read_patch(&path.0, &story.source(), "2.0").unwrap();
    assert_eq!(other.preview.status, "version");
    assert_eq!(other.preview.matched, 5);
    assert_ne!(other.preview.digest, exact.preview.digest);
    story.fingerprint = "b".repeat(64);
    story.stamps[4] = format!("text:{}", "b".repeat(64));
    let changed = read_patch(&path.0, &story.source(), "1.0").unwrap();
    assert_ne!(changed.preview.digest, exact.preview.digest);
    assert_eq!(changed.preview.status, "partial");
    assert_eq!(changed.preview.matched, 4);
    assert!(!changed.translations.contains_key(&story.entries[4].source));
    story.entries[2].source = "Now taking a bus".into();
    let changed = read_patch(&path.0, &story.source(), "2.0").unwrap();
    assert_eq!(changed.preview.status, "partial");
    assert_eq!(changed.preview.matched, 3);
    assert!(!changed.translations.contains_key("Now taking a bus"));
    assert_eq!(changed.preview.translations, 5);
    assert_eq!(changed.preview.total, 5);
}

#[test]
fn rejects_unrelated_games_even_when_most_keys_are_shared_menus() {
    let path = Temp::new("dlpatch");
    let mut story = Story::new(6);
    for e in &mut story.entries[..4] {
        e.kind = Kind::Interface;
    }
    write_patch(&path.0, &metadata(), &story.source(), &story.map, &[]).unwrap();
    story.fingerprint = "c".repeat(64);
    story.entries[4].source = "Another story".into();
    story.entries[5].source = "Another scene".into();
    assert!(read_patch(&path.0, &story.source(), "1.0").is_err());
}

#[test]
fn rejects_invalid_translations_terms_and_preexisting_files() {
    let path = Temp::new("dlpatch");
    let story = Story::new(4);
    let mut invalid = story.map.clone();
    invalid.insert(story.entries[0].source.clone(), "[unsafe]".into());
    assert!(write_patch(&path.0, &metadata(), &story.source(), &invalid, &[]).is_err());
    invalid.remove(&story.entries[0].source);
    assert!(write_patch(&path.0, &metadata(), &story.source(), &invalid, &[]).is_err());
    assert!(write_patch(
        &path.0,
        &metadata(),
        &story.source(),
        &story.map,
        &[Term::default()]
    )
    .is_err());
    assert!(!path.0.exists());
    fs::write(&path.0, "existing").unwrap();
    assert!(write_patch(&path.0, &metadata(), &story.source(), &story.map, &[]).is_err());
    assert_eq!(fs::read_to_string(&path.0).unwrap(), "existing");
}

fn stress(n: usize) {
    let path = Temp::new("dlpatch");
    let story = Story::new(n);
    let start = std::time::Instant::now();
    write_patch(&path.0, &metadata(), &story.source(), &story.map, &[]).unwrap();
    let export = start.elapsed();
    let package = read_patch(&path.0, &story.source(), "1.0").unwrap();
    let import = start.elapsed() - export;
    assert_eq!(package.translations, story.map);
    assert_eq!(package.preview.matched, n);
    assert_eq!(package.preview.status, "exact");
    eprintln!(
        "{n} rows, {} bytes, export={export:.3?} import={import:.3?}",
        fs::metadata(&path.0).unwrap().len()
    );
}

#[test]
#[ignore = "large package round trip"]
fn package_100k() {
    stress(100_000);
}

#[test]
#[ignore = "large package round trip"]
fn package_300k() {
    stress(300_000);
}

#[test]
fn independent_zip_is_self_contained_and_cannot_be_imported() {
    let path = Temp::new("zip");
    let story = Story::new(6);
    let mut settings = FontSettings::default();
    settings.dialogue.scale = 125;
    settings.name.font = "original".into();
    write_zip(&path.0, &metadata(), &story.map, &settings).unwrap();
    let mut zip = zip::ZipArchive::new(fs::File::open(&path.0).unwrap()).unwrap();
    assert_eq!(zip.len(), 4);
    let mut script = String::new();
    zip.by_name("game/zz_droplingo.rpy")
        .unwrap()
        .read_to_string(&mut script)
        .unwrap();
    let parsed = droplingo_core::parse_patch(&script).unwrap();
    assert_eq!(parsed.translations, story.map);
    assert_eq!(parsed.settings, settings);
    assert!(script.contains(fonts::PORTABLE_FONT));
    assert!(!script.contains(":/") && !script.contains(r":\"));
    for (name, source) in [
        (fonts::PORTABLE_FONT, fonts::bundled_font().unwrap()),
        (fonts::PORTABLE_LICENSE, fonts::bundled_license().unwrap()),
    ] {
        let mut data = Vec::new();
        zip.by_name(&format!("game/{name}"))
            .unwrap()
            .read_to_end(&mut data)
            .unwrap();
        assert_eq!(data, fs::read(source).unwrap());
    }
    let mut instructions = String::new();
    zip.by_name("README.txt")
        .unwrap()
        .read_to_string(&mut instructions)
        .unwrap();
    for text in [
        "安装",
        "卸载",
        "夜间列车",
        "1.0",
        "2.0",
        "翻译组",
        "zz_droplingo.rpyc",
        fonts::PORTABLE_FONT,
        fonts::PORTABLE_LICENSE,
    ] {
        assert!(instructions.contains(text), "missing {text}");
    }
    drop(zip);
    let disguised = Temp::new("dlpatch");
    fs::copy(&path.0, &disguised.0).unwrap();
    assert!(inspect(&disguised.0).is_err());
}

#[test]
fn rejects_export_of_private_fonts_and_paths() {
    let path = Temp::new("zip");
    let story = Story::new(3);
    let settings = FontSettings::uniform("D:/private/custom.ttf");
    assert!(write_zip(&path.0, &metadata(), &story.map, &settings).is_err());
    let mut data = metadata();
    data.author = r"D:\private\custom.ttf".into();
    assert!(write_zip(&path.0, &data, &story.map, &FontSettings::default()).is_err());
    assert!(!path.0.exists());
}

#[test]
fn original_font_zip_explains_which_files_to_install_and_uninstall() {
    let path = Temp::new("zip");
    let story = Story::new(4);
    let settings = FontSettings::uniform("original");
    write_zip(&path.0, &metadata(), &story.map, &settings).unwrap();
    let mut zip = zip::ZipArchive::new(fs::File::open(&path.0).unwrap()).unwrap();
    let mut script = String::new();
    zip.by_name("game/zz_droplingo.rpy")
        .unwrap()
        .read_to_string(&mut script)
        .unwrap();
    assert!(!script.contains(fonts::PORTABLE_FONT));
    assert_eq!(
        droplingo_core::parse_patch(&script).unwrap().settings,
        settings
    );
    let mut readme = String::new();
    zip.by_name("README.txt")
        .unwrap()
        .read_to_string(&mut readme)
        .unwrap();
    assert!(readme.contains("游戏原字体"));
    for name in zip
        .file_names()
        .map(Result::unwrap)
        .filter(|n| n.starts_with("game/"))
    {
        assert!(readme.contains(name.as_ref()), "missing {name}");
    }
}
