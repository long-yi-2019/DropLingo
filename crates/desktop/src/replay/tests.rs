use super::*;

#[cfg(windows)]
#[test]
#[ignore = "needs the pinned SDK on D: and Windows AppContainer support"]
fn rendered_probe_detects_gaps_and_corrected_font_flags() {
    use std::{fs, path::Path};
    let root = std::env::temp_dir().join(format!("DropLingo.TestReplay.{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let game = root.join("game");
    fs::create_dir(&game).unwrap();
    fs::write(
        game.join("script.rpy"),
        include_str!("../../../../scripts/replay/fixture.rpy"),
    )
    .unwrap();
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/fonts/NotoSansSC-Regular.otf"),
        game.join("cn.otf"),
    )
    .unwrap();
    let g = Game::open(&root).unwrap();
    let first = run(&g, &|| false).unwrap();
    assert!(
        first.complete && first.menu && first.dialogue && first.input && first.opening,
        "{first:?}"
    );
    assert!(
        first
            .candidates
            .contains(&"An untranslated introduction.".to_owned()),
        "{first:?}"
    );
    assert!(
        first.missing > 0 && first.missing_chars.contains('戏'),
        "{first:?}"
    );
    assert!(first.italic > 0, "{first:?}");
    fs::write(
        game.join("fixed.rpy"),
        r#"init 989 python:
    config.font_replacement_map[("DejaVuSans.ttf", False, False)] = ("cn.otf", False, False)
    config.font_replacement_map[("cn.otf", False, True)] = ("cn.otf", False, False)
translate None strings:
    old "An untranslated introduction."
    new "开场中文。"
"#,
    )
    .unwrap();
    let second = run(&g, &|| false).unwrap();
    assert!(
        second.complete && second.menu && second.dialogue && second.input && second.opening,
        "{second:?}"
    );
    assert!(second.layouts >= 4, "{second:?}");
    assert_eq!(second.missing, 0, "{second:?}");
    assert_eq!(second.italic, 0, "{second:?}");
    assert!(second.candidates.is_empty(), "{second:?}");
    assert_eq!(fs::read_dir(&game).unwrap().count(), 3);
    assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
    fs::remove_dir_all(root).unwrap();
}

#[test]
#[ignore = "requires the disposable game created by the private GW regression"]
fn specific_replay_gw085() {
    let game = Game::open(std::path::Path::new(
        &std::env::var_os("DROPLINGO_CASE").unwrap(),
    ))
    .unwrap();
    let report = run(&game, &|| false).unwrap();
    println!(
        "menu={} opening={} input={} dialogue={} layouts={} missing={} italic={} candidates={}",
        report.menu,
        report.opening,
        report.input,
        report.dialogue,
        report.layouts,
        report.missing,
        report.italic,
        report.candidates.len()
    );
    assert!(
        report.complete
            && report.menu
            && report.input
            && report.dialogue
            && report.italic == 0
            && report.missing == 0
    );
}

#[test]
fn incomplete_runs_never_pass_on_a_menu_alone() {
    let menu = r#"DLP1 {"where":"menu","missing":"","cjk":true,"italic":false}"#;
    assert!(summarize(menu, true).is_err());
    let guarded = format!("DLP1 guard\n{menu}\nDLP1 end\n[rpytest] Status: PASSED");
    let sample = summarize(&guarded, true).unwrap();
    assert!(sample.menu && !sample.opening && !sample.complete);
    let checked = guarded.replace(
        "DLP1 end",
        "DLP1 {\"where\":\"say\",\"missing\":\"英英字\",\"cjk\":true,\"italic\":true}\nDLP1 end",
    );
    let result = summarize(&checked, true).unwrap();
    assert!(result.menu && result.dialogue && result.opening && result.complete);
    assert_eq!(result.layouts, 2);
    assert_eq!((result.missing, result.italic), (3, 1));
    assert_eq!(result.missing_chars, "英字");
    assert!(!summarize(&checked, false).unwrap().complete);
}

#[test]
fn only_bounded_full_strings_survive_the_untrusted_channel() {
    let mut output = String::from("DLP1 guard\n");
    for word in [
        "A valid prompt.",
        "A valid prompt.",
        "a\0b",
        &"x".repeat(9000),
    ] {
        let record = serde_json::json!({"where":"input","cjk":false,"italic":false,"missing":"","candidate":word});
        output.push_str(&format!("DLP1 {record}\n"));
    }
    let report = summarize(&output, false).unwrap();
    assert_eq!(report.candidates, ["A valid prompt."]);
    assert!(report.input && !report.menu && !report.complete);
    assert!(summarize("DLP1 guard\nDLP1 {}\n", true).is_err());
}
