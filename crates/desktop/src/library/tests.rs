use super::*;
use std::{
    fs,
    sync::atomic::{AtomicUsize, Ordering},
};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "DropLingo 游戏库测试 {}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn library(&self) -> LibraryStore {
        LibraryStore::new(self.0.join("profile"))
    }

    fn game(&self, title: &str) -> LibraryEntry {
        let path = self.0.join(title);
        fs::create_dir_all(path.join("game")).unwrap();
        LibraryEntry {
            path: path.to_str().unwrap().into(),
            summary: Summary {
                name: "同名游戏".into(),
                version: "1.0".into(),
                status: Status::Scanned,
                done: 0,
                total: 200,
            },
            pinned: false,
            missing: false,
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn fresh_library_is_empty_and_removing_only_forgets_the_index() {
    let f = Fixture::new();
    let store = f.library();
    let empty = store.list().unwrap();
    assert_eq!(
        serde_json::to_value(empty).unwrap(),
        serde_json::json!({"entries": [], "lastPath": null})
    );
    let game = f.game("保持原样");
    for path in [
        "profile/settings.json",
        "profile/workspaces/previous.sqlite3",
        "保持原样/game/saves/persistent",
        "保持原样/game/zz_droplingo.rpy",
        "保持原样/game/script.rpy",
    ] {
        let p = f.0.join(path);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, b"untouched").unwrap();
    }
    store.remember(&game, None).unwrap();
    assert_eq!(
        f.library().list().unwrap().entries.as_slice(),
        std::slice::from_ref(&game)
    );
    let empty = store.remove(&game.path).unwrap();
    assert!(empty.entries.is_empty() && empty.last_path.is_none());
    for path in [
        "profile/settings.json",
        "profile/workspaces/previous.sqlite3",
        "保持原样/game/saves/persistent",
        "保持原样/game/zz_droplingo.rpy",
        "保持原样/game/script.rpy",
    ] {
        assert_eq!(fs::read(f.0.join(path)).unwrap(), b"untouched");
    }
}

#[test]
fn aliases_merge_without_clobbering_pin_and_last_open_is_independent_of_pins() {
    let f = Fixture::new();
    let store = f.library();
    let mut a = f.game("A");
    let b = f.game("B");
    let mut c = f.game("C");
    c.pinned = true;
    c.missing = true;
    assert!(!store.remember(&c, None).unwrap().entries[0].pinned);
    store.remember(&a, None).unwrap();
    store.pin(&a.path, true).unwrap();
    a.path = f.0.join("A/game").to_str().unwrap().into();
    a.summary.status = Status::Translating;
    a.summary.done = 32;
    assert_eq!(store.remember(&a, None).unwrap().entries.len(), 2);
    let executable = f.0.join("A/launch.exe");
    fs::write(&executable, b"test").unwrap();
    a.path = executable.to_str().unwrap().into();
    a.summary.version = "2.0".into();
    a.summary.status = Status::Paused;
    store.remember(&a, None).unwrap();
    a.pinned = true;
    store.remember(&b, None).unwrap();
    let loaded = f.library().list().unwrap();
    assert_eq!(loaded.entries.len(), 3);
    assert_eq!(loaded.entries[0], a);
    assert_eq!(loaded.entries[1], b);
    assert!(!loaded.entries[2].missing);
    assert_eq!(loaded.last_path.as_ref(), Some(&b.path));
    let unpinned = store.pin(&a.path, false).unwrap();
    assert_eq!(unpinned.entries[0], b);
    assert_eq!(store.remove(&b.path).unwrap().last_path, Some(a.path));
}

#[test]
fn moving_a_missing_game_is_atomic_and_preserves_pin() {
    let f = Fixture::new();
    let store = f.library();
    let a = f.game("旧位置");
    let b = f.game("另一个");
    store.remember(&a, None).unwrap();
    store.pin(&a.path, true).unwrap();
    store.remember(&b, None).unwrap();
    fs::rename(f.0.join("旧位置"), f.0.join("搬家")).unwrap();
    let before = store.list().unwrap();
    assert!(before.entries[0].missing);
    assert!(store.remember(&b, Some(&a.path)).is_err());
    assert_eq!(store.list().unwrap(), before);
    let mut moved = a.clone();
    moved.path = f.0.join("搬家").to_str().unwrap().into();
    let after = store.remember(&moved, Some(&a.path)).unwrap();
    assert_eq!(after.entries.len(), 2);
    assert!(after.entries[0].pinned && !after.entries[0].missing);
    assert_eq!(after.last_path.as_ref(), Some(&moved.path));
    assert!(store.remember(&moved, Some(&a.path)).is_err());
    assert_eq!(store.list().unwrap(), after);
}

#[test]
fn bad_input_never_changes_an_existing_entry() {
    let f = Fixture::new();
    let store = f.library();
    let a = f.game("O'Brien");
    let before = store.remember(&a, None).unwrap();
    for path in ["", "O'Brien", "../game", f.0.to_str().unwrap()] {
        assert!(store
            .remember(
                &LibraryEntry {
                    path: path.into(),
                    ..a.clone()
                },
                None
            )
            .is_err());
    }
    assert!(store
        .remember(
            &LibraryEntry {
                summary: Summary {
                    done: 201,
                    ..a.summary.clone()
                },
                ..a.clone()
            },
            None
        )
        .is_err());
    assert!(store
        .remember(
            &LibraryEntry {
                summary: Summary {
                    name: "   ".into(),
                    ..a.summary.clone()
                },
                ..a.clone()
            },
            None
        )
        .is_err());
    assert!(store.pin("", true).is_err());
    assert!(store.remove("").is_err());
    assert_eq!(store.list().unwrap(), before);
    let mut raw = serde_json::to_value(a).unwrap();
    assert_eq!(raw["status"], "scanned");
    raw["status"] = "unknown".into();
    assert!(serde_json::from_value::<LibraryEntry>(raw).is_err());
}

#[test]
fn corrupt_database_is_reported_without_resetting_it() {
    let f = Fixture::new();
    let db = f.0.join("profile/library.sqlite3");
    fs::create_dir(db.parent().unwrap()).unwrap();
    fs::write(&db, b"not a database").unwrap();
    assert!(f.library().list().is_err());
    assert!(f.library().remember(&f.game("试玩版"), None).is_err());
    assert_eq!(fs::read(&db).unwrap(), b"not a database");
}

#[cfg(windows)]
mod covers {
    use super::*;
    use base64::{engine::general_purpose::STANDARD, Engine};

    fn write_png(path: &Path, w: u32, h: u32) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut encoder = png::Encoder::new(fs::File::create(path).unwrap(), w, h);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&vec![255; (4 * w * h) as usize])
            .unwrap();
    }

    fn dimensions(cover: &LibraryCover) -> (u32, u32) {
        let data = STANDARD
            .decode(cover.src.strip_prefix("data:image/png;base64,").unwrap())
            .unwrap();
        let reader = png::Decoder::new(std::io::Cursor::new(data))
            .read_info()
            .unwrap();
        reader.info().size()
    }

    #[test]
    fn literal_gui_background_is_preferred_and_cannot_expand_the_art_allowlist() {
        let f = Fixture::new();
        let db = f.library();
        let game = f.game("主菜单");
        let dir = f.0.join("主菜单/game");
        let script = dir.join("gui.rpy");
        db.remember(&game, None).unwrap();
        write_png(&dir.join("gui/main_menu.png"), 80, 40);
        write_png(&dir.join("gui/title.png"), 160, 90);
        write_png(&dir.join("saves/title.png"), 320, 180);
        let size = || dimensions(&db.cover(&game.path).unwrap().expect("local menu art"));
        fs::write(
            &script,
            "\u{feff}define gui.main_menu_background = 'gui/title.png'   # selected explicitly",
        )
        .unwrap();
        assert_eq!(size(), (160, 90));
        for value in [
            "'gui/../saves/title.png'",
            "'saves/title.png'",
            "'gui/title.png' + dynamic",
            "'gui/main_menu.webp'",
        ] {
            fs::write(dir.join("gui/main_menu.webp"), b"RIFF\0\0\0\0WEBPcorrupt!").unwrap();
            fs::write(
                &script,
                format!("define gui.main_menu_background = {value}"),
            )
            .unwrap();
            assert_eq!(size(), (80, 40), "{value}");
        }
        fs::write(&script, "define gui.main_menu_background = 'gui/title.png'").unwrap();
        fs::OpenOptions::new()
            .write(true)
            .open(&script)
            .unwrap()
            .set_len(1 << 20)
            .unwrap();
        assert_eq!(size(), (80, 40));
    }

    #[test]
    fn declared_static_webp_precedes_same_stem_png_with_or_without_wic_webp() {
        let f = Fixture::new();
        let db = f.library();
        let game = f.game("菜单冲突");
        let dir = f.0.join("菜单冲突/game");
        db.remember(&game, None).unwrap();
        write_png(&dir.join("gui/main_menu.png"), 80, 40);
        let menu = dir.join("gui/main_menu.webp");
        // Self-made 112x70 VP8L and 64x48 VP8 solid colour swatches.
        let lossless = "UklGRiQAAABXRUJQVlA4TBcAAAAvb0ARAAfQ4ZL3rf8BICH8v69E9D+VBgA=";
        let lossy="UklGRkoAAABXRUJQVlA4ID4AAACQAwCdASpAADAAPm02mEkkIyKhIqgAgA2JZwB2AAAv/zT4QkWAAP7yiH//+YJ+v3z57UP/xQCkcMwAAAAAAA==";
        let bytes = STANDARD.decode(lossless).unwrap();
        fs::write(&menu, &bytes).unwrap();
        let png = db.cover(&game.path).unwrap().unwrap();
        assert_eq!(dimensions(&png), (80, 40));
        fs::write(
            dir.join("gui.rpy"),
            "define gui.main_menu_background = \"gui/main_menu.webp\"",
        )
        .unwrap();
        for (sample, size) in [(lossless, (112, 70)), (lossy, (64, 48))] {
            fs::write(&menu, STANDARD.decode(sample).unwrap()).unwrap();
            let preferred = db.cover(&game.path).unwrap().unwrap();
            if preferred.src.starts_with("data:image/webp;") {
                assert_eq!(preferred.src, format!("data:image/webp;base64,{sample}"));
                assert_eq!(
                    serde_json::to_value(&preferred).unwrap()["fallbackSrc"],
                    png.src
                );
            } else {
                assert_eq!(dimensions(&preferred), size);
            }
        }
        fs::write(&menu, &bytes[..26]).unwrap();
        assert_eq!(db.cover(&game.path).unwrap().unwrap().src, png.src);
    }

    #[test]
    fn only_registered_paths_can_load_bounded_cover_before_icon() {
        let f = Fixture::new();
        let db = f.library();
        let game = f.game("书架");
        let root = f.0.join("书架/game");
        write_png(&root.join("gui/main_menu.png"), 1600, 900);
        write_png(&root.join("gui/window_icon.png"), 64, 64);
        assert!(db.cover(&game.path).unwrap().is_none());
        db.remember(&game, None).unwrap();
        let image = db
            .cover(&game.path)
            .unwrap()
            .expect("registered main menu cover");
        assert_eq!(image.kind, "cover");
        assert_eq!(dimensions(&image), (960, 540));
        db.remove(&game.path).unwrap();
        assert!(db.cover(&game.path).unwrap().is_none());
    }

    #[test]
    fn rejected_art_skips_to_valid_icon_without_scanning_story_or_saves() {
        let f = Fixture::new();
        let db = f.library();
        let game = f.game("坏图");
        let root = f.0.join("坏图/game");
        db.remember(&game, None).unwrap();
        write_png(&root.join("saves/cover.png"), 512, 512);
        write_png(&root.join("images/story/cover.png"), 512, 512);
        write_png(&root.join("gui/main_menu.png"), 9000, 64);
        fs::write(root.join("cover.png"), b"<svg/>").unwrap();
        fs::File::create(root.join("gui/title.png"))
            .unwrap()
            .set_len(9 << 20)
            .unwrap();
        assert!(db.cover(&game.path).unwrap().is_none());
        write_png(&root.join("gui/window_icon.png"), 64, 64);
        let image = db.cover(&game.path).unwrap().expect("window icon fallback");
        assert_eq!(image.kind, "icon");
        assert_eq!(dimensions(&image), (64, 64));
    }

    #[test]
    fn reads_project_icon_from_selected_executable_location_without_running_it() {
        let f = Fixture::new();
        let db = f.library();
        let mut game = f.game("项目图标");
        let root = f.0.join("项目图标");
        let exe = root.join("App.exe");
        fs::write(&exe, b"not a real exe").unwrap();
        game.path = exe.to_str().unwrap().to_string();
        db.remember(&game, None).unwrap();
        assert!(db.cover(&game.path).unwrap().is_none());
        fs::write(
            root.join("icon.ico"),
            include_bytes!("../../../../apps/desktop/src-tauri/icons/icon.ico"),
        )
        .unwrap();
        let image = db.cover(&game.path).unwrap().expect("local icon");
        assert_eq!(image.kind, "icon");
        assert_eq!(dimensions(&image), (128, 128));
    }
}
