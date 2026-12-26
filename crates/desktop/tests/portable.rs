//! Offline end-to-end verification of the standalone ZIP on a second game
//! directory. Run with cargo test -p droplingo-desktop --test portable -- --ignored.
#![cfg(windows)]

#[path = "../../../tests/sdk/runner.rs"]
mod runner;

use droplingo_core::fonts::{FontSettings, PORTABLE_FONT, PORTABLE_LICENSE};
use droplingo_desktop::package::{write_zip, Metadata};
use std::{fs, io::Read, path::Path};

// 8.x renders a screen. 7.x's SDL dummy driver cannot create a window, so
// use its own font engine to draw the same translated line offscreen.
const GAME: &str = r#"
define config.gl_enable = False

style say_dialogue:
    font "DejaVuSans.ttf"
    size 24

screen probe():
    text _("Last train.") style "say_dialogue" id "line"

label main_menu:
    if renpy.version_tuple[0] >= 8:
        show screen probe
        $ renpy.pause(0.15, hard=True)
        python:
            widget = renpy.get_displayable("probe", "line")
            actual = "".join(widget.text)
            glyphs = [g for p in widget.get_layout().paragraph_glyphs for g in p]
            used = widget.style
            missing = sum(1 for g in glyphs if g.glyph == 0)
    else:
        python:
            import pygame_sdl2 as pygame
            from renpy.text.font import get_font
            actual = renpy.translate_string("Last train.")
            used = style.say_dialogue
            font = get_font(used.font, used.size, False, False, 0, True, False,
                            used.hinting, 1.0, "freetype", None, None)
            glyphs = font.glyphs(actual)
            def pixels(c):
                surface = pygame.Surface((96, 96), pygame.SRCALPHA, 32)
                surface.fill((0, 0, 0, 0))
                font.draw(surface, 10, 50, (255,255,255,255), font.glyphs(c), 0, False, None)
                return bytearray(surface.get_at((x, y))[3] for y in range(96) for x in range(96))
            # 7.x's FreeType path does not populate Glyph.glyph. Compare the
            # actual rendered pixels to the font's missing-character bitmap.
            absent = pixels(u"\uffff")
            rendered = [pixels(c) for c in actual if not c.isspace()]
            missing = sum(1 for bitmap in rendered if bitmap == absent or not any(bitmap))
    python:
        import json, os
        result = [actual, used.font, used.size, len(glyphs), missing]
        with open(os.path.join(config.basedir, "rendered.json"), "wb") as observed:
            observed.write(json.dumps(result).encode("utf-8"))
        renpy.quit()

label start:
    return
"#;

fn verify_render(project: &Path, sdk: &str, expected: (&str, &str, u32)) {
    let logs = runner::run(project, sdk, &[]);
    let path = project.join("rendered.json");
    let (text, font, size, glyphs, missing): (String, String, u32, usize, usize) =
        serde_json::from_slice(&fs::read(&path).unwrap_or_else(|e| panic!("{e}\n{logs}"))).unwrap();
    fs::remove_file(path).unwrap();
    assert_eq!((text.as_str(), font.as_str(), size), expected);
    assert!(glyphs > 0);
    assert_eq!(missing, 0);
    eprintln!("Ren'Py {sdk}: {text} ({font}, {size}px), {glyphs} rendered glyphs");
}

fn portable_round_trip(sdk: &str) {
    let work = std::env::temp_dir().join(format!("portable-{sdk}-{}", std::process::id()));
    fs::create_dir(&work).unwrap();
    let project = work.join("Second computer");
    let game = project.join("game");
    fs::create_dir_all(&game).unwrap();
    fs::write(game.join("script.rpy"), GAME).unwrap();
    let zip = work.join("station.zip");
    let meta = Metadata {
        game_name: "Station".into(),
        game_version: "1.0".into(),
        author: "DropLingo tests".into(),
        patch_version: "1.0".into(),
    };
    let mut settings = FontSettings::default();
    settings.dialogue.scale = 125;
    write_zip(
        &zip,
        &meta,
        &[("Last train.".into(), "末班车。".into())].into(),
        &settings,
    )
    .unwrap();
    let mut archive = zip::ZipArchive::new(fs::File::open(&zip).unwrap()).unwrap();
    for file in ["zz_droplingo.rpy", PORTABLE_FONT, PORTABLE_LICENSE] {
        let path = game.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut bytes = Vec::new();
        archive
            .by_name(&format!("game/{file}"))
            .unwrap()
            .read_to_end(&mut bytes)
            .unwrap();
        fs::write(path, bytes).unwrap();
    }
    drop(archive);
    fs::remove_file(zip).unwrap();
    let script = fs::read_to_string(game.join("zz_droplingo.rpy")).unwrap();
    assert!(!script.contains(":/") && !script.contains(r":\"));
    verify_render(&project, sdk, ("末班车。", PORTABLE_FONT, 30));
    // Follow the ZIP's manual uninstall procedure. No DropLingo process,
    // translation client or locally installed Chinese font is needed here.
    for file in [
        "zz_droplingo.rpy",
        "zz_droplingo.rpyc",
        PORTABLE_FONT,
        PORTABLE_LICENSE,
    ] {
        fs::remove_file(game.join(file)).unwrap();
    }
    verify_render(&project, sdk, ("Last train.", "DejaVuSans.ttf", 24));
    assert_eq!(fs::read_to_string(game.join("script.rpy")).unwrap(), GAME);
    fs::remove_dir_all(work).unwrap();
}

#[test]
#[ignore = "requires the local Windows 8.6.2 SDK"]
fn portable_8() {
    portable_round_trip("8.6.2");
}

#[test]
#[ignore = "requires the local Windows 7.8.7 SDK"]
fn portable_7() {
    portable_round_trip("7.8.7");
}
