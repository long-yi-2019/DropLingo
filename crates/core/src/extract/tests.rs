use super::extract;
use crate::{Entry, Kind, Kind::*};

#[test]
fn scan_limits_include_cloned_paths_and_speakers_across_scripts() {
    let mut output = super::Collector::new(&|| false);
    let path = "patch.rpa!chapter/intro.rpyc";
    let speaker = "long_name";
    let script = format!("{speaker} \"x\"");
    let bytes = std::mem::size_of::<Entry>()
        + std::mem::size_of::<crate::Scene>()
        + path.len()
        + speaker.len()
        + 1;
    output.remaining = 2 * bytes - 1;
    output.scan(path, &script, false).unwrap();
    assert_eq!(output.remaining, bytes - 1);
    let error = output.scan(path, &script, false).unwrap_err();
    assert!(error.contains(path) && error.contains("上限"), "{error}");
    assert_eq!(output.entries.len(), 1);
}

#[test]
fn scan_cancels_inside_one_script_and_inside_a_long_literal() {
    use std::cell::Cell;
    for script in [
        "\"test\"\n".repeat(20_000),
        format!("\"{}\"", "a".repeat(1 << 20)),
    ] {
        let polls = Cell::new(0);
        let cancel = || {
            polls.set(polls.get() + 1);
            polls.get() >= 3
        };
        let mut output = super::Collector::new(&cancel);
        let error = output.scan("x.rpy", &script, false).unwrap_err();
        assert_eq!(error, crate::SCAN_CANCELLED);
        assert!(output.entries.len() < 20_000);
    }
}

#[test]
fn scan_rejects_an_unbounded_logical_statement() {
    let script = "$ x = [".to_owned() + &"1,".repeat(150_000) + "]";
    let error = super::Collector::new(&|| false)
        .scan("x.rpy", &script, false)
        .unwrap_err();
    assert!(error.contains("x.rpy") && error.contains("语句"), "{error}");
}

fn check(script: &str, expected: &[(usize, Kind, Option<&str>, &str)]) {
    let path = "chapters/序章.rpy";
    let entries: Vec<Entry> = expected
        .iter()
        .map(|&(line, kind, speaker, source)| Entry {
            file: path.into(),
            line,
            kind,
            speaker: speaker.map(str::to_owned),
            source: source.into(),
        })
        .collect();
    assert_eq!(extract(path, script), entries);
}

#[test]
fn hello_game_in_source_order() {
    check(
        include_str!("../../../../tests/games/hello/game/script.rpy"),
        &[
            (1, Character, Some("a"), "Alice"),
            (2, Character, Some("b"), "Bob"),
            (9, Narration, None, "It was a beautiful morning."),
            (10, Dialogue, Some("a"), "Good morning, [guest]!"),
            (
                11,
                Dialogue,
                Some("b"),
                "{i}Silver Moon Academy{/i} is open.",
            ),
            (12, Dialogue, Some("a"), "You have [mana] Mana.\nReady?"),
            (14, Choice, None, "Go to the academy"),
            (18, Choice, None, "Stay here"),
            (23, Dialogue, Some("b"), "Welcome to Silver Moon Academy."),
            (27, Dialogue, Some("a"), "See you tomorrow."),
        ],
    );
}

#[test]
fn japanese_speakers_attributes_and_repeated_lines() {
    let script = r##"define a = Character(
    _('葵'), # comment
    image="aoi", color="#fafafa")
label start:
    a happy -sad @ smile "おかえり、[guest]！" nointeract with dissolve
    '蓮' '{b}夜行列車{/b}が来たよ。'
    a "おかえり、[guest]！" (what_color="#aaa")
"##;
    check(
        &format!("\u{feff}{}", script.replace('\n', "\r\n")),
        &[
            (2, Character, Some("a"), "葵"),
            (5, Dialogue, Some("a"), "おかえり、[guest]！"),
            (6, Character, Some("蓮"), "蓮"),
            (6, Dialogue, Some("蓮"), "{b}夜行列車{/b}が来たよ。"),
            (7, Dialogue, Some("a"), "おかえり、[guest]！"),
        ],
    );
}

#[test]
fn menu_conditions_and_nested_say() {
    check(
        r#"menu ticket:
    "切符はあと [tickets] 枚。\n乗る？"
    "列車に乗る" (icon="train.png") if route == "open":
        "夕暮れの駅に着いた。"
    "駅で待つ":
        b "ここで一緒に待とう。"
"#,
        &[
            (2, Narration, None, "切符はあと [tickets] 枚。\n乗る？"),
            (3, Choice, None, "列車に乗る"),
            (4, Narration, None, "夕暮れの駅に着いた。"),
            (5, Choice, None, "駅で待つ"),
            (6, Dialogue, Some("b"), "ここで一緒に待とう。"),
        ],
    );
}

#[test]
fn static_screen_labels_and_marked_expressions_only() {
    check(
        r##"define config.name = _("Game title")
screen hud():
    vbox:
        text "Mana [mana]" color "#fff"
        textbutton _("Go") action [Notify(_("Leaving")), Jump("next")]
        textbutton 'Back' action Return("back")
        text variable
        add "bg.jpg"
        key "K_ESCAPE" action Return()
    $ names = [_("Name"), _ ( 'Age' ), some_("skip")]
    text "Hello " + name
    text _("also " + name)
"##,
        &[
            (1, Interface, None, "Game title"),
            (4, Interface, None, "Mana [mana]"),
            (5, Interface, None, "Go"),
            (5, Interface, None, "Leaving"),
            (6, Interface, None, "Back"),
            (10, Interface, None, "Name"),
            (10, Interface, None, "Age"),
        ],
    );
}

#[test]
fn init_prefix_preserves_screen_scope_without_filtering_dialogue_by_name() {
    for prefix in ["", "init ", "init -501 ", "init 12 ", "init +2 "] {
        check(
            &format!(
                r#"{prefix}screen settings(
    current=None,
):
    style_prefix "radio"
    variant "small"
    if current:
        frame:
            background "gui/panel.png"
            id "window"
            text "Music Volume"
            textbutton _("Return") action Return()
    else:
        add "gui/splash.png"
        input id "input"
        text "small"
label start:
    variant "small"
    style_prefix "radio"
    "gui/panel.png"
    menu:
        "Return":
            pass
"#
            ),
            &[
                (10, Interface, None, "Music Volume"),
                (11, Interface, None, "Return"),
                (15, Interface, None, "small"),
                (17, Dialogue, Some("variant"), "small"),
                (18, Dialogue, Some("style_prefix"), "radio"),
                (19, Narration, None, "gui/panel.png"),
                (21, Choice, None, "Return"),
            ],
        );
    }
}

#[test]
fn init_prefix_keeps_configuration_out_of_say_and_preserves_marked_strings() {
    check(
        r##"init -1 style slider is default:
    thumb "gui/slider/[prefix_]thumb.png"
    color "#000"
    font "Example.ttf"
init 2 transform fade_in:
    block:
        "demo.png"
init image rain:
    "rain.png"
init +3 python:
    helper = _("Keep me")
init -1:
    screen grouped():
        layout "subtitle"
        text _("Title")
init -1 define friend = Character("June")
label start:
    friend "Hello!"
"##,
        &[
            (11, Interface, None, "Keep me"),
            (15, Interface, None, "Title"),
            (16, Character, Some("friend"), "June"),
            (18, Dialogue, Some("friend"), "Hello!"),
        ],
    );
}

#[test]
fn ignores_non_player_strings_and_returns_to_script_after_dedent() {
    check(
        r#"# _("comment")
init -2 python:
    def helper():
        "Docstring"
        return "internal"
    names = [
        "internal",
    ]
    print('not _("a call")')
    value = _("Marked")
define n = Character(None, color="white")
define x = Character("Dr. " + surname)
default destination = "north"
image background:
    "bg.png"
    pause 1.0
label start:
    play music "bgm.ogg"
    queue sound "ding.wav"
    voice "v.ogg"
    show expression "hero.png" as hero
    scene expression "map.png"
    $ route = "target"
    if route == "target":
        jump expression "end"
    call expression "end"
    return "debug"
translate spanish start_xyz:
    e "Hola."
translate spanish strings:
    old "Hello"
    new "Hola"
translate spanish python:
    name = _("foreign")
label end:
    "Done." # _("comment")
"#,
        &[
            (10, Interface, None, "Marked"),
            (36, Narration, None, "Done."),
        ],
    );
}

#[test]
fn renpy_say_escapes_and_tags_preserve_runtime_keys() {
    check(
        r##"e "She said \"hey\",  [names[0]!q]!\n{color=#f00}Red{/color}" # ok
'It\'s \\new! \[guest] \{tag} 90\% \u8463'
"One   line
  continued."
"Save{#verb}"
r"Raw  \n \[name]"
e r"Also  raw\n"
"##,
        &[
            (
                1,
                Dialogue,
                Some("e"),
                "She said \"hey\", [names[0]!q]!\n{color=#f00}Red{/color}",
            ),
            (2, Narration, None, r"It's \new! [[guest] {{tag} 90%% 董"),
            (3, Narration, None, "One line continued."),
            (5, Narration, None, "Save{#verb}"),
            (6, Narration, None, r"Raw  \n \[name]"),
            (7, Dialogue, Some("e"), r"Also  raw\n"),
        ],
    );
}

#[test]
fn python_literals_keep_spaces_and_use_python_escapes() {
    check(
        r##"define a = Character('O\'Neil')
"O'Neil" "Hi!"
screen info():
    text "Item  \tDetails"
    textbutton _("Save  \x26 \u518d\U0001F680") action Return()
    text _("Windows C:\\new\tend")
    text _('Keep \[ and \{')
    text r"Notes\n"
"##,
        &[
            (1, Character, Some("a"), "O'Neil"),
            (2, Character, Some("O'Neil"), "O'Neil"),
            (2, Dialogue, Some("O'Neil"), "Hi!"),
            (4, Interface, None, "Item  \tDetails"),
            (5, Interface, None, "Save  & 再🚀"),
            (6, Interface, None, "Windows C:\\new\tend"),
            (7, Interface, None, r"Keep \[ and \{"),
            (8, Interface, None, r"Notes\n"),
        ],
    );
}

#[test]
fn triple_quoted_say_splits_paragraphs_and_tracks_physical_lines() {
    check(
        r#"label start:
    narrator """
    First  line.
    Continued.

    {clear}

    Last "line".
    """
    "After."
"#,
        &[
            (3, Dialogue, Some("narrator"), "First line. Continued."),
            (8, Dialogue, Some("narrator"), "Last \"line\"."),
            (10, Narration, None, "After."),
        ],
    );
}

#[test]
fn skips_blank_and_incomplete_literals() {
    check(
        r#"e ""
text "  "
define a = Character("")
$ msg = _("")
"Keep me"
e "unfinished"#,
        &[(5, Narration, None, "Keep me")],
    );
}

#[test]
fn supports_character_priorities_and_keyword_names_but_skips_expressions() {
    check(
        r#"define -1 a = Character(name = _("葵"), image = "aoi")
define b = Character(image="bob", name='Bob')
define c = Character("player.name", dynamic=True)
define d = DynamicCharacter("sidekick.name")
define e = Character("Eve", dynamic=False)
define f = Character("Teacher" if formal else "Friend")
define g = Character(display_name(), image="guest")
define h = Character("Unknown", dynamic=flag)
"#,
        &[
            (1, Character, Some("a"), "葵"),
            (2, Character, Some("b"), "Bob"),
            (5, Character, Some("e"), "Eve"),
        ],
    );
}

#[test]
fn continuations_keep_code_strings_out_of_dialogue() {
    check(
        r#"label start:
    $ code = \
        "internal"
    voice \
        "line.ogg"
    e 1 @ happy \
        "Hey!" id greeting
    "After."
"#,
        &[
            (7, Dialogue, Some("e"), "Hey!"),
            (8, Narration, None, "After."),
        ],
    );
}

#[test]
fn independent_visibility_pass_recovers_captions_and_prompts_in_script_order() {
    check(
        r#"label start:
    show text "Two  days.\n[hero] {i}arrives{/i}." at truecenter with fade
    $ hero = renpy.call_screen(
        "input", prompt="Who  are you?", default="Hero")
    hide text
    "We finally meet."
    python:
        town = renpy.input('Town name', default="Harbor")
        house = renpy.input(prompt=r"House\nName")
    show text "Two  days.\n[hero] {i}arrives{/i}.":
        xalign 0.5
    call screen input(prompt="Choose a title.")
    $ renamed = renpy.call_screen('input', "Call me...", length=12)
    show expression Text("Final chapter", font="fine.ttf") as chapter
    scene text 'The end.' with fade
screen status():
    text ("Lamp  status")
    textbutton ('Use') action Return("internal")
"#,
        &[
            (2, Narration, None, "Two  days.\n[hero] {i}arrives{/i}."),
            (4, Interface, None, "Who  are you?"),
            (6, Narration, None, "We finally meet."),
            (8, Interface, None, "Town name"),
            (9, Interface, None, r"House\nName"),
            (10, Narration, None, "Two  days.\n[hero] {i}arrives{/i}."),
            (12, Interface, None, "Choose a title."),
            (13, Interface, None, "Call me..."),
            (14, Narration, None, "Final chapter"),
            (15, Narration, None, "The end."),
            (17, Interface, None, "Lamp  status"),
            (18, Interface, None, "Use"),
        ],
    );
}

#[test]
fn independent_visibility_pass_does_not_retranslate_marked_literals_or_assets() {
    check(
        r#"show hero happy
show text _("Caption") with fade
show expression "hero.png" as hero
show text ("Half " + name)
show text "Half " + name
show text caption
show text f"Half {name}"
$ title = renpy.input(_("Title"), default="ignored")
$ value = renpy.call_screen("custom", prompt="irrelevant")
$ value = renpy.call_screen("input", prompt=make("private"), default="unused")
$ value = other.renpy.input("private")
call screen input(prompt=variable)
init python:
    log("renpy.input('debug')")
    result = renpy.input("Name", default=_("Alice"))
    # renpy.input("Do not translate")
translate spanish start:
    show text "Hola"
"#,
        &[
            (2, Interface, None, "Caption"),
            (8, Interface, None, "Title"),
            (15, Interface, None, "Name"),
            (15, Interface, None, "Alice"),
        ],
    );
}
