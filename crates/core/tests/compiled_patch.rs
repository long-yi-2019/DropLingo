use droplingo_core::Game;
use std::fs;

#[test]
fn only_matching_renpy_7_or_8_compiled_stamps_can_be_removed() {
    let root = std::env::temp_dir().join(format!("droplingo-stamp-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    fs::create_dir(root.join("game")).unwrap();
    let game = Game::open(&root).unwrap();
    let translations = [("Hello".into(), "你好".into())].into();
    let cache = game.directory().join("zz_droplingo.rpyc");
    for stamp in ["_2026-08-05", ""] {
        let source = game.install(&translations, None).unwrap();
        let mut data = fs::read(&source).unwrap();
        fs::write(&cache, b"RENPY RPC2-not-our-stamp00000").unwrap();
        assert!(game.uninstall().is_err());
        assert!(cache.is_file() && source.is_file());
        data.extend_from_slice(stamp.as_bytes());
        let digest = md5::compute(data);
        let mut compiled = b"RENPY RPC2".to_vec();
        compiled.extend_from_slice(&digest.0);
        fs::write(&cache, compiled).unwrap();
        game.uninstall().unwrap();
        assert!(!cache.exists() && !source.exists());
    }
    fs::remove_dir(root.join("game")).unwrap();
    fs::remove_dir(root).unwrap();
}
