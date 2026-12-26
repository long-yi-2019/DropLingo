use droplingo_core::{fonts::*, parse_patch, portable_patch, Game};
use sha2::{Digest, Sha256};
use std::{fs, path::PathBuf};

#[cfg(windows)]
#[path = "../../../tests/sdk/runner.rs"]
mod runner;

struct Sample(PathBuf);

impl Sample {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("droplingo-font-{}-{name}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        fs::create_dir(dir.join("game")).unwrap();
        Self(dir)
    }

    fn game(&self) -> Game {
        Game::open(&self.0).unwrap()
    }
}

impl Drop for Sample {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn signed(body: &str) -> String {
    format!(
        "# DropLingo v1 sha256={:x}\n{body}",
        Sha256::digest(body.as_bytes())
    )
}

#[test]
fn a_matching_hash_alone_must_not_authorize_overwriting_an_arbitrary_script() {
    let sample = Sample::new("foreign");
    let game = sample.game();
    let path = game.directory().join("zz_droplingo.rpy");
    let content = signed("init python:\n    pass\n");
    fs::write(&path, &content).unwrap();
    assert!(game.uninstall().is_err());
    assert_eq!(fs::read_to_string(path).unwrap(), content);
}

#[test]
fn patch_output_permission_is_documented_without_changing_rc1_templates() {
    for (file, expected) in [
        (
            include_str!("../src/common_ui.rpy.in"),
            "5b2fae03bc216cb00624198be4e49d5944d8ed5fcc7721637a27139666659d41",
        ),
        (
            include_str!("../src/replace_fonts.rpy.in"),
            "53ba9f330b3d8bc5ea78c352dbe7b593cc813175945b0faac8bf30d5850459f8",
        ),
    ] {
        let (notice, body) = file.split_once('\n').unwrap();
        assert!(notice.contains("PATCH-EXCEPTION.txt"));
        assert_eq!(format!("{:x}", Sha256::digest(body.as_bytes())), expected);
    }
    let rows = [("Hello".to_string(), "你好".to_string())].into();
    let script = portable_patch(&rows, &FontSettings::uniform("bundled")).unwrap();
    assert!(!script.contains("PATCH-EXCEPTION.txt"));
    assert_eq!(parse_patch(&script).unwrap().translations, rows);
}

#[test]
fn chinese_fallback_ships_with_its_license() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/fonts");
    assert!(dir.join("NotoSansSC-Regular.otf").is_file());
    let license = fs::read_to_string(dir.join("OFL.txt")).unwrap();
    assert!(license.contains("SIL OPEN FONT LICENSE Version 1.1"));
}

#[test]
fn font_probe_reads_real_names_and_deduplicates_missing_visible_characters() {
    let info = inspect_font("bundled").unwrap();
    assert!(info.chinese && info.name.contains("Noto"));
    assert_eq!(info.source, "bundled");
    assert_eq!(
        preview_font("bundled").unwrap(),
        fs::read(bundled_font().unwrap()).unwrap()
    );
    let report = check_fonts(
        &FontSettings::default(),
        "简体中文，{b}测试{/b}。\n[guest]\u{10ffff}\u{10ffff}{#\u{10fffe}}",
    )
    .unwrap();
    assert_eq!(report.len(), 1);
    assert_eq!(report[0].count, 1);
    assert_eq!(report[0].missing, "\u{10ffff}");
    let recommended = recommend_font("中文游戏");
    assert!(inspect_font(&recommended).unwrap().chinese);
}

#[test]
fn local_fonts_require_real_bounded_font_data_even_when_installing() {
    let sample = Sample::new("custom");
    let path = sample.0.join("我的字体@常规.OTF");
    let id = path.to_str().unwrap();
    fs::copy(bundled_font().unwrap(), &path).unwrap();
    let custom = inspect_font(id).unwrap();
    assert_eq!(custom.source, "custom");
    assert!(custom.chinese);
    let settings = FontSettings::uniform(id);
    let game = sample.game();
    let (installed, _) = game
        .install_styled_checked(&dictionary(), &settings, None)
        .unwrap();
    assert_eq!(game.read_patch().unwrap().settings, settings);
    // Ren'Py interprets the text before the first @ as a collection index.
    let script = fs::read_to_string(installed).unwrap();
    assert!(script.contains(&format!("font \"0@{}\"", id.replace('\\', "/"))));
    game.uninstall().unwrap();
    fs::write(&path, b"This is not a font.").unwrap();
    assert!(game
        .install_styled_checked(&dictionary(), &settings, None)
        .is_err());
    assert!(!game.installed().unwrap());
    for font in [
        id,
        "test.ttf",
        "//server/font.ttc",
        "http://domain/font.ttf",
        "original",
        "C:/data.ini",
    ] {
        assert!(preview_font(font).is_err(), "{font}");
    }
    fs::File::create(&path).unwrap().set_len(65 << 20).unwrap();
    assert!(inspect_font(id).is_err());
}

#[cfg(windows)]
#[test]
fn detects_installed_collection_and_latin_ttf_using_their_character_maps() {
    let list = list_fonts();
    assert!(list.iter().any(|f| f.font == "bundled" && f.chinese));
    assert!(list.iter().any(|f| f.source == "system"));
    let arial = list
        .iter()
        .find(|f| f.font.to_ascii_lowercase().ends_with("/arial.ttf"));
    if let Some(arial) = arial {
        assert!(!arial.chinese);
        let settings = FontSettings::uniform(&arial.font);
        let report = check_fonts(&settings, "abc汉汉字").unwrap();
        assert_eq!(report[0].count, 2);
        assert!(inspect_font(&report[0].recommended).unwrap().chinese);
    }
    if let Some(font) = droplingo_core::chinese_font() {
        assert!(list.iter().any(|f| f.font == font && f.chinese), "{font}");
    }
}

#[cfg(windows)]
#[test]
fn preview_exposes_the_same_first_face_as_renpy_without_a_ttc_container() {
    let Some(path) = droplingo_core::chinese_font().filter(|p| p.ends_with(".ttc")) else {
        return;
    };
    let bytes = fs::read(&path).unwrap();
    let preview = preview_font(&path).unwrap();
    assert!(!preview.starts_with(b"ttcf"));
    let first = ttf_parser::Face::parse(&bytes, 0).unwrap();
    let standalone = ttf_parser::Face::parse(&preview, 0).unwrap();
    assert_eq!(first.number_of_glyphs(), standalone.number_of_glyphs());
    assert_eq!(first.glyph_index('简'), standalone.glyph_index('简'));
    let checksum = preview.as_chunks::<4>().0.iter().fold(0u32, |sum, block| {
        sum.wrapping_add(u32::from_be_bytes(*block))
    });
    assert_eq!(checksum, 0xb1b0afba);
}

#[cfg(windows)]
#[test]
#[ignore = "requires .tools/renpy-8.6.2-sdk"]
fn engine_scales_each_game_style_and_displays_the_bundled_font() {
    let mut settings = FontSettings::default();
    settings.dialogue.scale = 125;
    settings.name.scale = 75;
    settings.choice.scale = 200;
    settings.interface.scale = 50;
    engine_test(
        "renpy",
        &settings,
        r#"
style say_dialogue:
    size 32
style say_label:
    size 36
style choice_button_text:
    size 24

testcase fonts:
    assert text "走"
    assert eval (style.say_dialogue.size == 40)
    assert eval (style.say_label.size == 27)
    assert eval (style.choice_button_text.size == 48)
    assert eval (style.button_text.size == 13)
    assert eval (style.default.size == 10)
    assert eval (style.button_text.font.endswith("NotoSansSC-Regular.otf"))
"#,
    );
}

#[cfg(windows)]
#[test]
#[ignore = "requires .tools/renpy-8.6.2-sdk"]
fn engine_keeps_inherited_original_dialogue_independent_from_interface() {
    let mut settings = FontSettings::default();
    settings.dialogue.font = "original".into();
    settings.interface.scale = 150;
    engine_test(
        "inheritance",
        &settings,
        r#"
style say_dialogue is default
style say_label is default
style choice_button_text is button_text

testcase fonts:
    assert text "走"
    assert eval (style.say_dialogue.size == 20)
    assert eval (style.say_dialogue.font == "DejaVuSans.ttf")
    assert eval (style.say_label.size == 20)
    assert eval (style.choice_button_text.size == 26)
    assert eval (style.button_text.size == 39)
"#,
    );
}

#[cfg(windows)]
fn engine_test(id: &str, settings: &FontSettings, test: &str) {
    let sample = Sample::new(id);
    let game = sample.game();
    fs::write(
        game.directory().join("script.rpy"),
        format!(
            r#"
define config.gl_enable = False
init python:
    config.needs_redraw_callbacks.append(lambda: True)

style default:
    size 20
    font "DejaVuSans.ttf"
style button_text:
    size 26

label main_menu:
    call screen main_menu
    return

screen main_menu():
    textbutton _("Go") action Start()

label start:
    return

{test}
"#
        ),
    )
    .unwrap();
    let (_, revision) = game
        .install_styled_checked(&dictionary(), settings, None)
        .unwrap();
    let logs = runner::run(
        &sample.0,
        "8.6.2",
        &["test", "--nopersist", "--report-detailed"],
    );
    assert!(logs.contains("Assertions :"), "{logs}");
    game.uninstall_checked(revision).unwrap();
}

fn dictionary() -> std::collections::BTreeMap<String, String> {
    [
        ("Say \"hi\".\n[guest]".into(), "说“嗨”。\n[guest]".into()),
        ("Go".into(), "走".into()),
    ]
    .into()
}

#[test]
fn portable_fonts_preserve_each_scale_and_only_use_relative_paths() {
    let mut settings = FontSettings::default();
    settings.dialogue.scale = 115;
    settings.name.scale = 200;
    settings.choice.scale = 50;
    settings.interface.font = "original".into();
    let patch = portable_patch(&dictionary(), &settings).unwrap();
    assert!(patch.contains("font \"droplingo_fonts/NotoSansSC-Regular.otf\""));
    assert!(!patch.contains(":/"));
    let parsed = parse_patch(&patch).unwrap();
    assert_eq!(parsed.translations, dictionary());
    assert_eq!(parsed.settings, settings);
    assert_eq!(parsed.revision.id().len(), 64);
    for scale in [0, 49, 201] {
        settings.name.scale = scale;
        assert!(portable_patch(&dictionary(), &settings).is_err());
    }
    settings.name.scale = 100;
    for font in ["../foreign.ttf", "C:/Windows/Fonts/msyh.ttc", "other.otf"] {
        settings.name.font = font.into();
        assert!(portable_patch(&dictionary(), &settings).is_err());
    }
}

#[test]
fn legacy_and_styled_patches_can_be_read_and_restyled_without_translation() {
    let sample = Sample::new("styles");
    let game = sample.game();
    for font in [None, Some("C:/Windows/Fonts/msyh.ttc")] {
        game.install(&dictionary(), font).unwrap();
        let old = game.read_patch().unwrap();
        assert_eq!(
            old.settings,
            FontSettings::uniform(font.unwrap_or("original"))
        );
        let mut settings = FontSettings::default();
        settings.name.scale = 90;
        let (path, revision) = game
            .install_styled_checked(&old.translations, &settings, Some(old.revision))
            .unwrap();
        let current = game.read_patch().unwrap();
        assert_eq!(current.translations, dictionary());
        assert_eq!(current.settings, settings);
        assert_eq!(revision.id(), current.revision.id());
        assert!(game
            .install_styled_checked(&old.translations, &settings, Some(old.revision))
            .is_err());
        assert!(path.is_file());
        game.uninstall_checked(revision).unwrap();
    }
}

#[test]
fn malicious_or_invalid_content_is_rejected_even_when_resigned() {
    let patch = portable_patch(&dictionary(), &FontSettings::default()).unwrap();
    let body = patch.split_once('\n').unwrap().1;
    for altered in [
        body.replace("走", "去 [guest]"),
        body.replace("走", "去\"\n    pass\n    \""),
        body.replace(PORTABLE_FONT, "../secret.otf"),
        body.replace("say_dialogue:", "unknown:"),
        format!("{body}\n    old \"Go\"\n    new \"去\"\n"),
        format!("{body}init python:\n    pass\n"),
    ] {
        assert!(parse_patch(&signed(&altered)).is_err(), "{altered}");
    }
    assert!(parse_patch(&patch.replace("走", "去")).is_err());
}

#[test]
fn recovery_preserves_python_literal_spacing_without_collapsing_distinct_keys() {
    let rows = [
        ("A  B".into(), "甲  乙".into()),
        ("A B".into(), "甲 乙".into()),
        ("  C   D".into(), "  丙   丁".into()),
    ]
    .into();
    let patch = portable_patch(&rows, &FontSettings::default()).unwrap();
    assert!(patch.contains(r#""A\u0020\u0020B""#));
    assert_eq!(parse_patch(&patch).unwrap().translations, rows);
    let old = signed("translate None strings:\n\n    old \"A  B\"\n    new \"甲  乙\"\n");
    assert_eq!(parse_patch(&old).unwrap().translations["A  B"], "甲  乙");
}

#[test]
fn recovery_preserves_inline_emphasis_tokens_but_disables_synthetic_slant() {
    let rows = [("{b}{i}Go{/i}{/b}".into(), "{b}{i}开始{/i}{/b}".into())].into();
    let patch = portable_patch(&rows, &FontSettings::default()).unwrap();
    assert!(patch.contains("config.font_replacement_map"));
    assert!(patch.contains("config.change_language_callbacks"));
    assert!(patch.contains("config.language_callbacks["));
    assert!(patch.contains("renpy.game.preferences.language is None"));
    assert_eq!(parse_patch(&patch).unwrap().translations, rows);
    let original = portable_patch(&rows, &FontSettings::uniform("original")).unwrap();
    assert!(!original.contains("config.font_replacement_map"));
}

#[cfg(windows)]
#[test]
fn recovery_uses_local_glyph_checks_and_protects_icons_and_originals() {
    let sample = Sample::new("fallback");
    let game = sample.game();
    let fonts = game.directory().join("fonts");
    fs::create_dir(&fonts).unwrap();
    let latin = PathBuf::from(std::env::var_os("WINDIR").unwrap()).join("Fonts/arial.ttf");
    for name in ["Demo Text.ttf", "Inline.ttf", "Icons.ttf", "NotUsed.ttf"] {
        fs::copy(&latin, fonts.join(name)).unwrap();
    }
    fs::copy(bundled_font().unwrap(), fonts.join("Native.otf")).unwrap();
    let script = r#"
style menu_text_per:
    font "fonts/Demo Text.ttf"
define gui.text_font = "fonts/Native.otf"
screen custom():
    text "{font=fonts/Inline.ttf}Go{/font}"
    text "X" font "fonts/Icons.ttf"
    text "Y" font "fonts/Missing.ttf"
    text "Z" font "../outside.ttf"
    text "A" font "fonts/Invalid.ttf"
# font "fonts/NotUsed.ttf"
label start:
    "Welcome."
"#;
    fs::write(game.directory().join("script.rpy"), script).unwrap();
    fs::write(fonts.join("Invalid.ttf"), b"not a font").unwrap();
    let (installed, id) = game
        .install_checked(&dictionary(), Some("bundled"), None)
        .unwrap();
    let patch = fs::read_to_string(installed).unwrap();
    assert!(patch.contains("fonts/Demo Text.ttf"));
    assert!(patch.contains("fonts/Inline.ttf"));
    for avoid in [
        "Icons.ttf",
        "Missing.ttf",
        "NotUsed.ttf",
        "Invalid.ttf",
        "../",
        "Native.otf",
    ] {
        assert!(!patch.contains(avoid), "{avoid}");
    }
    let parsed = parse_patch(&patch).unwrap();
    let portable = portable_patch(&parsed.translations, &parsed.settings).unwrap();
    assert!(portable.contains("fonts/Demo Text.ttf") && !portable.contains(":/"));
    assert_eq!(parse_patch(&portable).unwrap().settings, parsed.settings);
    game.uninstall_checked(id).unwrap();
    assert_eq!(
        fs::read_to_string(game.directory().join("script.rpy")).unwrap(),
        script
    );
    assert_eq!(
        fs::read(fonts.join("Demo Text.ttf")).unwrap(),
        fs::read(latin).unwrap()
    );
}

#[test]
fn fallback_is_a_closed_template_including_the_old_styled_format() {
    let mut settings = FontSettings::default();
    for bad in [
        "../x.ttf",
        "C:/font.ttf",
        "//server/x.ttf",
        "fonts/NUL.ttf",
        "x.ttf\"\n    pass",
        "face.woff",
        "fonts/COM2.ttf",
        "foo\\bar.otf",
    ] {
        settings.fallback = vec![bad.into()];
        assert!(portable_patch(&dictionary(), &settings).is_err(), "{bad}");
    }
    settings.fallback = vec!["fonts/UI.ttf".into()];
    let patch = portable_patch(&dictionary(), &settings).unwrap();
    let body = patch.split_once('\n').unwrap().1;
    for body in [
        body.replace("table.update(pairs)", "table.clear()"),
        body.replace("fonts/UI.ttf", "../UI.ttf"),
        body.replace("退出", "Quit"),
        body.replace("True)]", "False)]"),
    ] {
        assert!(parse_patch(&signed(&body)).is_err());
    }
    let default = portable_patch(&dictionary(), &FontSettings::default()).unwrap();
    let old_style = default
        .split_once('\n')
        .unwrap()
        .1
        .split_once("init 990 python hide:")
        .unwrap()
        .0;
    let old = signed(&format!(
        "{old_style}translate None strings:\n\n    old \"Go\"\n    new \"走\"\n"
    ));
    assert_eq!(parse_patch(&old).unwrap().settings, FontSettings::default());
}

#[cfg(windows)]
#[test]
#[ignore = "requires .tools/renpy-8.6.2-sdk"]
fn engine_menu_fallback_preserves_weight_disables_slant_and_reverts_on_language_change() {
    let sample = Sample::new("fallback-engine");
    let game = sample.game();
    let dir = game.directory();
    fs::create_dir_all(dir.join("tl/None")).unwrap();
    fs::write(
        dir.join("tl/None/common.rpym"),
        r#"translate None strings:
    old "Quit"
    new "Quit"
    old "Continue"
    new "Resume"
"#,
    )
    .unwrap();
    fs::create_dir_all(dir.join("fonts")).unwrap();
    let latin = PathBuf::from(std::env::var_os("WINDIR").unwrap()).join("Fonts/arial.ttf");
    fs::copy(latin, dir.join("fonts/Menu.ttf")).unwrap();
    fs::write(dir.join("script.rpy"), r#"
define config.gl_enable = False
init python:
    config.needs_redraw_callbacks.append(lambda: True)
    config.font_replacement_map[("fonts/Menu.ttf", False, True)] = ("DejaVuSans.ttf", False, True)
    def good_letters():
        layout = renpy.get_displayable("main_menu", "sample").get_layout()
        glyphs = [g for line in layout.paragraph_glyphs for g in line if 0x3400 <= g.character <= 0x9fff]
        return len(glyphs) == 2 and all(g.glyph for g in glyphs)
translate None strings:
    old "Return"
    new "Return"
translate test strings:
    old "Sample"
    new "Example"
style custom_menu:
    font "fonts/Menu.ttf"
    italic True
screen main_menu():
    vbox:
        text "{b}{i}Go{/i}{/b}" style "custom_menu" id "sample"
        text _("Quit")
label main_menu:
    call screen main_menu
    return
label start:
    return
testcase fallback:
    advance until screen "main_menu"
    pause 0.25
    assert eval (good_letters())
    assert eval (renpy.translate_string("Quit") == "退出")
    assert eval (renpy.translate_string("Return") == "Return")
    assert eval (renpy.translate_string("Continue") == "Resume")
    assert eval (renpy.translate_string("A  B") == "甲  乙")
    assert eval (config.font_replacement_map[("fonts/Menu.ttf", True, True)] == (style.default.font, True, False))
    assert eval (config.font_replacement_map[(style.default.font, False, True)] == (style.default.font, False, False))
    $ renpy.change_language("test")
    assert eval (renpy.translate_string("Sample") == "Example")
    assert eval (("fonts/Menu.ttf", True, True) not in config.font_replacement_map)
    assert eval (config.font_replacement_map[("fonts/Menu.ttf", False, True)] == ("DejaVuSans.ttf", False, True))
    $ renpy.change_language(None)
    assert eval (config.font_replacement_map[("fonts/Menu.ttf", True, True)] == (style.default.font, True, False))
"#).unwrap();
    let rows = [
        ("{b}{i}Go{/i}{/b}".into(), "{b}{i}开始{/i}{/b}".into()),
        ("A  B".into(), "甲  乙".into()),
    ]
    .into();
    let (_, rev) = game.install_checked(&rows, Some("bundled"), None).unwrap();
    let logs = runner::run(
        &sample.0,
        "8.6.2",
        &["test", "--nopersist", "--report-detailed"],
    );
    assert!(logs.contains("[rpytest] Status: PASSED"), "{logs}");
    game.uninstall_checked(rev).unwrap();
}
