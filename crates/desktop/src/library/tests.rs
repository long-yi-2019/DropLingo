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
