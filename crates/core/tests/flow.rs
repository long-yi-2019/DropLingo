//! Offline user-visible strings must follow data, never variable spellings.
use droplingo_core::{Game, Scan};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn scan(files: &[(&str, &str)]) -> Scan {
    static ID: AtomicUsize = AtomicUsize::new(0);
    let path = std::env::temp_dir().join(format!(
        "dl-flow-{}-{}",
        std::process::id(),
        ID.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&path).unwrap();
    let f = Fixture(path);
    for (name, body) in files {
        let p = f.0.join("game").join(name);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, body).unwrap();
    }
    let s = Game::open(&f.0).unwrap().scan().unwrap();
    assert_eq!(s.scenes.len(), s.entries.len());
    s
}
fn includes(s: &Scan, yes: &[&str], no: &[&str]) {
    for x in yes {
        assert!(s.entries.iter().any(|e| &e.source == x), "missing {x}");
    }
    for x in no {
        assert!(!s.entries.iter().any(|e| &e.source == x), "unexpected {x}");
    }
}
#[test]
fn init_prefix_shares_the_normal_screen_flow_and_table_semantics() {
    let s = scan(&[(
        "ui.rpy",
        r#"init -501 screen popup(
        caption, amount
):
    style_prefix "panel"
    vbox:
        text caption
        text "[amount]"
        text _("Existing")
init 10 translate None strings:
    old "Existing"
    new "已有"
label start:
    show screen popup("Found an apple", 3)
    "Back to the story"
"#,
    )]);
    includes(
        &s,
        &["Found an apple", "[amount]", "Back to the story"],
        &["panel", "Existing", "已有"],
    );
    assert_eq!(s.excluded, ["Existing"]);
    assert_eq!(s.flow.translation_state(None).skipped, 1);
}

#[test]
fn killed_definitions_scopes_and_branch_joins() {
    let s = scan(&[(
        "story.rpy",
        r#"screen tips():
    $ step = "stale"
    if a:
        $ step = "Pick berries"
    elif b:
        $ step = "Find the key"
    else:
        $ step = "Take a break"
    text "[step!t]"
    text "{s}" + "[step!t]" + "{/s}"
    $ step = "too late"
screen hidden():
    $ step = "other scope"
screen subtitle():
    $ other = "Go " + "north"
    text other
    $ hint = "Start"
    if x:
        $ hint = "Continue"
    text hint
"#,
    )]);
    includes(
        &s,
        &[
            "Pick berries",
            "Find the key",
            "Take a break",
            "Go north",
            "Start",
            "Continue",
        ],
        &["stale", "other scope", "Go ", "north", "too late"],
    );
    assert_eq!(
        s.entries
            .iter()
            .filter(|e| e.source == "Pick berries")
            .count(),
        1
    );
    assert_eq!(s.uncertain, 0);
}
#[test]
fn cross_file_widget_and_renamed_callback_with_containers() {
    let s = scan(&[
        (
            "a.rpy",
            r#"label start:
    "Base line"
    $ ring("counter", "Found a coin")
    $ ring(body="Found a book", code="flag")
    $ unconnected("never sent")
    $ renpy.notify("A short announcement")
"#,
        ),
        (
            "b.rpy",
            r#"init -1 python:
    queue = []
    def ring(code,body):
        batch = {"code": code, "title": body, "extra": "private"}
        queue.append(batch)
        renpy.show_screen("overlay")
init -501 screen overlay():
    for row in queue:
        use card(row["code"], row["title"]) id row["code"]
init -501 screen card(ref, value):
    text value color '#aaaaaa'
"#,
        ),
    ]);
    includes(
        &s,
        &["Found a coin", "Found a book", "A short announcement"],
        &[
            "counter",
            "flag",
            "private",
            "title",
            "never sent",
            "overlay",
        ],
    );
    assert_eq!(
        s.entries
            .iter()
            .find(|e| e.source == "Found a coin")
            .unwrap()
            .line,
        3
    );
}
#[test]
fn function_result_is_bound_to_its_call_and_literal_iteration_is_field_sensitive() {
    let s = scan(&[(
        "a.rpy",
        r#"init python:
    def echo(value):
        return value
    def cycle(x):
        return cycle(x)
screen log():
    text "Base"
    $ key = echo("not visible")
    $ msg = echo("A helpful hint")
    text msg
    $ goods = [{"name":"Tea","asset":"tea.png"},{"name":"Coffee","asset":"drink.ogg"}]
    for item in goods:
        text item["name"]
    text cycle("not a result")
    text external("not a return")
"#,
    )]);
    includes(
        &s,
        &["A helpful hint", "Tea", "Coffee"],
        &[
            "not visible",
            "name",
            "tea.png",
            "drink.ogg",
            "not a result",
            "not a return",
        ],
    );
    assert!(s.uncertain >= 2);
}
#[test]
fn translated_conflicts_and_logic_data_are_not_eligible() {
    let s = scan(&[
        (
            "a.rpy",
            r#"screen card():
    text "Already"
    $ id = "internal_key"
    $ path = "gui/pic.png"
    $ a = "Existing"
    $ b = "Already"
    if id == "internal_key":
        text a
    text b
    text path
    text "ID [id]"
    $ track = "music.ogg"
    text track
    $ fmt = "Name?"
    $ name = renpy.input(fmt)
"#,
        ),
        (
            "tl/None/other.rpym",
            "translate None strings:\n    old \"Existing\"\n    new \"Preserved\"",
        ),
        (
            "tl/fr/story.rpy",
            "screen card():\n    $ id=\"foreign text\"\n    text id\n",
        ),
    ]);
    includes(
        &s,
        &["Name?"],
        &[
            "Existing",
            "internal_key",
            "gui/pic.png",
            "music.ogg",
            "foreign text",
        ],
    );
    assert!(s.excluded.iter().any(|k| k == "Existing"));
    assert_eq!(
        s.entries.iter().filter(|e| e.source == "Already").count(),
        1
    );
}
#[test]
fn global_assignments_and_choices_do_not_translate_conditions() {
    let s = scan(&[(
        "a.rpy",
        r#"default status = ""
label sample:
    "Hello"
    if score:
        $ status = "Safe passage"
    else:
        $ status = "Watch out"
screen battle():
    text status
    text ("Critical hit!" if mode == "internal" else "Missed!")
"#,
    )]);
    includes(
        &s,
        &["Safe passage", "Watch out", "Critical hit!", "Missed!"],
        &["internal"],
    );
}

#[test]
fn returned_objects_store_and_show_actions_bind_fields_only() {
    let s = scan(&[(
        "sample.rpy",
        r#"init python:
    class Card:
        def __init__(self,title,body,internal):
            self.title=title
            self.body=body
            self.ref=internal
    def load():
        return [Card("Cross the river", "Build a boat", "secret flag"), Card("Launch", "Set sail", "other flag")]
    renpy.store.board = load()
screen board_list():
    text "Base"
    for row in board:
        text row.title
        textbutton "Inspect" action [Show("preview", current=row)]
screen preview(current):
    text current.body
"#,
    )]);
    includes(
        &s,
        &["Cross the river", "Build a boat", "Launch", "Set sail"],
        &["secret flag", "other flag", "preview"],
    );
}
#[test]
fn selected_record_via_tuple_unpack_and_screen_action() {
    let s = scan(&[(
        "sample.rpy",
        r#"init python:
    stock = {"Cocoa": {"tip":"Mix with milk","code":"secret"}, "Berries": {"tip":"Sour fruit", "code":"hidden"}}
screen pantry():
    text "Base"
    $ visible = []
    for name, record in stock.items():
        if known:
            $ visible.append((name, record, 12))
    for label, desc, count in visible:
        textbutton "Choose" action [SetVariable("chosen", label), SetVariable("choice", desc)]
    use pop(chosen,choice)
screen pop(item, attr):
    text _(item)
    text _(attr.get("tip", "Unknown"))
"#,
    )]);
    includes(
        &s,
        &["Cocoa", "Berries", "Mix with milk", "Sour fruit", "Unknown"],
        &["secret", "hidden", "tip", "code", "choice"],
    );
}
#[test]
fn unresolved_templates_and_scopes_are_reported_without_guessing() {
    let s = scan(&[(
        "sample.rpy",
        r#"screen info():
    text "Base"
    $ result = f"Obtained {amount}"
    text result
    text "Energy {}".format(amount)
    text "Buy " + external()
    $ detail = "Visible" if x else dynamic()
    text detail
    $ flag = "Never"
    text "[[flag!t]"
"#,
    )]);
    includes(
        &s,
        &["Visible"],
        &["Obtained {amount}", "Energy {}", "Buy ", "Never"],
    );
    assert_eq!(
        (s.flow.sites, s.flow.partial, s.flow.unknown, s.flow.added),
        (4, 1, 3, 1)
    );
    assert_eq!(s.uncertain, 4);
    assert!(s
        .flow
        .examples
        .iter()
        .any(|e| e.kind == "待确认模板" && e.source == "Obtained {amount}"));
}

#[test]
fn fixed_index_and_get_do_not_include_sibling_values() {
    let s = scan(&[(
        "sample.rpy",
        r#"screen rows():
    text "Base"
    $ names = ["First"]
    $ names.append("Hidden")
    $ names.append("Third")
    text names[0]
    text names[2]
    $ fields = {"id":"Keep secret", "id2":"Visible"}
    text fields.get("id" + field, "Do not guess")
    text fields.get("id2", "Unused")
    text fields.get("missing", "Missing key")
"#,
    )]);
    includes(
        &s,
        &["First", "Third", "Visible", "Missing key"],
        &["Keep secret", "Hidden", "Do not guess", "Unused"],
    );
}
#[test]
fn example_limit_keeps_non_variable_paths_and_budget_is_enforced() {
    let mut src = String::from("screen test():\n    text \"Base\"\n");
    for i in 0..40 {
        src.push_str(&format!("    $ v{i} = \"Title {i}\"\n    text v{i}\n"));
    }
    src.push_str("    $ fields = {\"caption\":\"Final hint\"}\n    text fields[\"caption\"]\n");
    src.push_str("screen inbox(msg=None, **kwargs):\n    text msg\nlabel start:\n");
    let args = (0..200)
        .map(|i| format!("key{i}=None"))
        .collect::<Vec<_>>()
        .join(", ");
    for _ in 0..100 {
        src.push_str(&format!("    show screen inbox({args})\n"));
    }
    let s = scan(&[("sample.rpy", &src)]);
    assert_eq!(s.flow.examples.len(), 30);
    assert!(s
        .flow
        .examples
        .iter()
        .any(|x| x.kind == "容器" && x.source == "Final hint"));
    assert!(s.flow.truncated);
    assert_eq!(
        s.flow.resolved + s.flow.partial + s.flow.unknown,
        s.flow.sites
    );
    assert_eq!(s.flow.added, 41);
}
#[test]
fn constant_formatting_uses_complete_rendered_keys_only() {
    let s = scan(&[(
        "sample.rpy",
        r#"screen results():
    text "Base"
    $ place = "Castle"
    $ tip = f"Go to {place}"
    text tip
    text "Enter {}".format(place)
    text "Moving to %s" % place
    text "Amount {count}".format(count=external())
"#,
    )]);
    includes(
        &s,
        &["Go to Castle", "Enter Castle", "Moving to Castle"],
        &[
            "Castle",
            "Go to {place}",
            "Enter {}",
            "Moving to %s",
            "Amount {count}",
        ],
    );
    assert_eq!(s.uncertain, 1);
}

#[test]
fn conditional_constructor_properties_and_filtered_results() {
    let s = scan(&[(
        "sample.rpy",
        r#"init python:
    class Card:
        def __init__(self, high):
            if high:
                self.title = "Rare card"
            else:
                self.title = "Common card"
screen show_card():
    text "Base"
    $ c = Card(high)
    text c.title
    $ hint = "On/Off"
    text hint
    $ icon = "asset.png"
    text icon
"#,
    )]);
    includes(&s, &["Rare card", "Common card", "On/Off"], &["asset.png"]);
    assert!(s.uncertain >= 1);
}

#[test]
fn non_rendered_interpolations_and_method_spelling_are_not_sinks() {
    let s = scan(&[(
        "sample.rpy",
        r#"screen hud():
    text "Base"
    $ debug = "Private label"
    $ book = {"[debug!t]": "Public hint"}
    text book.get("[debug!t]")
    $ obj.renpy.notify("Hidden notification")
    $ start = "Continue"
    $ other = "Exit"
    text ("[start!t]" if flag else other)
"#,
    )]);
    includes(
        &s,
        &["Public hint", "Continue", "Exit"],
        &["Private label", "Hidden notification"],
    );
}

#[test]
fn namespace_boundaries_negative_indices_and_correlated_phi() {
    let s = scan(&[(
        "sample.rpy",
        r#"init python in private_store:
    caption = "Private label"
screen hud():
    text "Base"
    text caption
    $ pair = ["Internal category", "Take a seat"]
    text pair[-1]
    if x:
        $ prefix = "Win "
        $ suffix = "gold"
    else:
        $ prefix = "Lose "
        $ suffix = "money"
    text prefix + suffix
"#,
    )]);
    includes(
        &s,
        &["Take a seat", "Win gold", "Lose money"],
        &[
            "Private label",
            "Internal category",
            "Win money",
            "Lose gold",
        ],
    );
    assert!(s.uncertain >= 1);
}
#[test]
fn exact_limit_before_last_arm_is_a_partial_result() {
    let items = (0..1024)
        .map(|i| format!("'Choice {i}'"))
        .collect::<Vec<_>>()
        .join(", ");
    let src=format!("screen hud():\n    $ items = [{items}]\n    for item in items:\n        text (item if mode else 'Unvisited')\n");
    let s = scan(&[("sample.rpy", &src)]);
    assert!(s.flow.truncated);
    assert_eq!((s.flow.partial, s.flow.resolved), (1, 0));
}

#[test]
fn punctuation_only_wrappers_are_not_proof_of_translated_values() {
    let s = scan(&[(
        "sample.rpy",
        r#"screen tooltip(title,body):
    text _("[title]: [body]")
    text "[hp] / [max_hp]"
    text "Hello, [name]"
"#,
    )]);
    assert_eq!(s.flow.added, 0);
    assert_eq!(s.uncertain, 1);
    assert!(s
        .flow
        .examples
        .iter()
        .any(|x| x.source == "[title]: [body]" && x.kind == "待确认模板"));
}

#[test]
fn branches_keep_their_correlated_fields_across_joins_and_missing_else() {
    let s = scan(&[(
        "branches.rpy",
        r#"screen hud():
    text "Base"
    $ a = "Find "
    $ b = "water"
    if ready:
        $ a = "Launch "
        $ b = "ship"
    elif tired:
        $ a = "Stop "
        $ b = "work"
    text a + b
    if ready:
        text a + "now"
    $ x = "West" if ready else "East"
    $ y = " coast" if not ready else " bank"
    text x + y
"#,
    )]);
    includes(
        &s,
        &[
            "Find water",
            "Launch ship",
            "Stop work",
            "Launch now",
            "West bank",
            "East coast",
        ],
        &[
            "Find ship",
            "Find work",
            "Launch work",
            "Launch water",
            "Stop water",
            "Stop ship",
            "Stop now",
            "Find now",
            "West coast",
            "East bank",
        ],
    );
    assert_eq!((s.flow.added, s.uncertain), (6, 0));
}

#[test]
fn path_arguments_are_bound_to_the_call_not_the_parameter_spelling() {
    let s = scan(&[
        (
            "callee.rpy",
            r#"init python:
    def verb(active):
        if active:
            return "Gain "
        else:
            return "Spend "
    def object(flag):
        return "a coin" if flag else "energy"
    def join(first, second):
        return first + second
"#,
        ),
        (
            "caller.rpy",
            r#"screen hud():
    text "Base"
    $ a = verb(success)
    $ b = object(flag=success)
    text join(a,b)
    text verb(False) + "a gem"
    use badge("Light ", "blue")
    use badge("Dark ", "red")
screen badge(prefix,color):
    text prefix + color
"#,
        ),
    ]);
    includes(
        &s,
        &[
            "Gain a coin",
            "Spend energy",
            "Spend a gem",
            "Light blue",
            "Dark red",
        ],
        &[
            "Gain energy",
            "Spend a coin",
            "Gain a gem",
            "Light red",
            "Dark blue",
        ],
    );
    assert_eq!(s.uncertain, 0);
}

#[test]
fn independent_boolean_dimensions_mutually_exclusive_cases_and_reassignment() {
    let s = scan(&[(
        "cases.rpy",
        r#"screen cases():
    text "Base"
    $ a = "Hot " if stage == "day" else "Cold "
    $ b = "night" if stage == "night" else "day"
    text a + b
    $ c = "Tall " if sky else "Short "
    $ d = "tree" if hill else "grass"
    text c + d
    $ sky = False
    $ e = "tower" if sky else "wall"
    text c + e
"#,
    )]);
    includes(
        &s,
        &[
            "Hot day",
            "Cold night",
            "Cold day",
            "Tall tree",
            "Short tree",
            "Tall grass",
            "Short grass",
            "Tall wall",
            "Short wall",
        ],
        &["Hot night", "Tall tower", "Short tower"],
    );
    assert_eq!(s.uncertain, 0);
}

#[test]
fn independent_path_explosion_cannot_synthesize_partial_translation_keys() {
    let parts = (0..14)
        .map(|i| format!("('Good ' if guard{i} else 'Bad ')"))
        .collect::<Vec<_>>()
        .join(" + ");
    let src=format!("screen hud():\n    text \"Base\"\n    text {parts}\n    $ keep = \"Afterward\"\n    text keep\n");
    let s = scan(&[("many.rpy", &src)]);
    includes(&s, &["Base", "Afterward"], &[]);
    assert!(s.flow.truncated);
    assert_eq!((s.flow.added, s.uncertain), (1, 1));
}

#[test]
fn fallthrough_returns_and_empty_fragments_preserve_possible_strings() {
    let s = scan(&[(
        "guarded.rpy",
        r#"init python:
    def prefix(stage):
        if stage == "found":
            return ""
        elif stage == "skip":
            return "Skip "
        return "Try "
screen hud():
    text "Base"
    $ action = prefix(step)
    if step == "found":
        $ description = "Done"
    elif step == "skip":
        $ description = "rest"
    else:
        $ description = "again"
    text action + description
"#,
    )]);
    includes(
        &s,
        &["Done", "Skip rest", "Try again"],
        &["Skip Done", "Skip again", "Try Done", "Try rest"],
    );
    assert_eq!((s.flow.added, s.uncertain), (3, 0));
}

#[test]
fn incompatible_boolean_and_string_conditions_exclude_phantom_values() {
    let s = scan(&[(
        "guarded.rpy",
        r#"screen hud():
    text "Base"
    $ a = "Enter " if region else "Pick "
    $ b = "the valley" if region == "valley" else "a place"
    text a + b
"#,
    )]);
    includes(
        &s,
        &["Enter the valley", "Enter a place", "Pick a place"],
        &["Pick the valley"],
    );
}

#[test]
fn oversized_elif_does_not_claim_complete_path_analysis() {
    let mut src = "screen choose():\n    text \"Base\"\n".to_owned();
    for i in 0..70 {
        let branch = if i == 0 { "if" } else { "elif" };
        src.push_str(&format!(
            "    {branch} f{i}:\n        $ left = 'A{i} '\n        $ right = 'B{i}'\n"
        ));
    }
    src.push_str("    else:\n        $ left='Next '\n        $ right='day'\n    text left+right\n");
    let s = scan(&[("many.rpy", &src)]);
    assert!(s.flow.truncated);
    assert_eq!((s.flow.added, s.uncertain), (0, 1));
}

#[test]
fn screen_labels_propagate_nested_bindings_before_rendering() {
    let s = scan(&[
        (
            "menu.rpy",
            r#"screen home():
    use card(ShowMenu("bad-key"), "New Game", 'Go traveling.', 'images/new.png')
    use card(Show("never"), tip="Read a book.", title="Read")
    button:
        tooltip "To the library."
    $ hint = GetTooltip()
    if hint:
        text hint.upper() font "font.ttf" size 16 offset (1, 2)
"#,
        ),
        (
            "widget.rpy",
            r#"screen card(action, title, tip, art='cover.png'):
    button:
        action action
        image art
        tooltip tip
        use label_box(title)
screen label_box(label):
    text label.upper() font "face.ttf" size 40
"#,
        ),
    ]);
    includes(
        &s,
        &[
            "NEW GAME",
            "READ",
            "GO TRAVELING.",
            "READ A BOOK.",
            "TO THE LIBRARY.",
        ],
        &[
            "new",
            "New Game",
            "Read",
            "READ A BOOK",
            "bad-key",
            "never",
            "cover.png",
            "font.ttf",
            "face.ttf",
        ],
    );
}

#[test]
fn screen_labels_resolve_bounded_transforms_and_description_wrappers() {
    let s = scan(&[(
        "options.rpy",
        r#"screen prefs():
    textbutton "mute everything".upper() action Preference("all mute", "toggle") text_font "f.ttf"
    text _p("Change the settings.")
    use slider("volume", "Adjust music here.")
    use slider("sound", "Adjust sound here.")
    use tab()
    $ key = "Main" if invited else "Guest"
    text (key + " ROOM").lower()
    text renpy.input("ignored").upper()
    text ("You are " + persistent.name).upper()
    text mysterious("internal-id").upper()
    text "cosmetic".upper("fake")
    text "bad".upper().unknown()
screen slider(label, description):
    text label.upper() xycenter (.5, .5)
    text _p(description) size 16
screen tab(label="your journal"):
    text label.title() align (.5, .5)
"#,
    )]);
    includes(
        &s,
        &[
            "MUTE EVERYTHING",
            "Change the settings.",
            "VOLUME",
            "SOUND",
            "Adjust music here.",
            "Adjust sound here.",
            "Your Journal",
            "main room",
            "guest room",
        ],
        &[
            "Mute Everything",
            "mute everything",
            "volume",
            "sound",
            "Main",
            "Guest",
            "ROOM",
            "you are ",
            "YOU ARE ",
            "INTERNAL-ID",
            "cosmetic",
            "COSMETIC",
            "BAD",
            "fake",
            "toggle",
            "f.ttf",
        ],
    );
}

#[test]
fn screen_labels_accept_default_show_actions_and_reject_unbound_tooltips() {
    let s = scan(&[(
        "dialog.rpy",
        r#"screen pop(label="Score board"):
    text label.title()
screen caller():
    textbutton "First" action ShowMenu("pop")
    textbutton "Second" action Show("pop", label="music room")
    text GetTooltip().upper()
    textbutton "Third" action NullAction() tooltip "Hover this."
screen elsewhere():
    button:
        tooltip "Not in caller."
label start:
    call screen pop("high scores")
"#,
    )]);
    includes(
        &s,
        &["Score Board", "Music Room", "High Scores", "HOVER THIS."],
        &["NOT IN CALLER.", "Not in caller.", "pop"],
    );
}

#[test]
fn screen_labels_wrapped_paragraphs_and_correlated_names() {
    let s = scan(&[(
        "dialog.rpy",
        r#"screen info():
    text "Caption"
    text _p("   Soft  break\n  continues\n\n Final paragraph.  ")
    use renderer("red", "star")
    use renderer("green", "moon")
screen renderer(prefix, suffix):
    text prefix.upper() + " " + suffix.title()
"#,
    )]);
    includes(
        &s,
        &[
            "Soft  break continues\n\nFinal paragraph.",
            "RED Star",
            "GREEN Moon",
        ],
        &["RED Moon", "GREEN Star"],
    );
}

#[test]
fn screen_labels_follow_conditional_nested_appends_by_column_only() {
    let s = scan(&[(
        "collection.rpy",
        r#"init python:
    pages = [{"items": [], "settings": []}, {"items": []}]
    def add_rows():
        global pages
        if unlocked:
            pages[0]["items"].append(["First story","short","internalId", "banner.webp"])
        if completed:
            pages[0]["items"].append(["Finale","long","ending", "cover.png"])
        if promo:
            pages[0]["settings"].append(["Config"])
        if opened:
            pages[1]["items"].append(["Hidden story","bonus"])
    def pick(i):
        renpy.store.heading = pages[0]["items"][0][0]
        renpy.store.category = pages[i]["items"][0][1]
screen gallery():
    text "Bookmark"
    text heading.upper()
    text category.title()
"#,
    )]);
    includes(
        &s,
        &["FIRST STORY", "FINALE", "Short", "Long", "Bonus"],
        &[
            "HIDDEN STORY",
            "CONFIG",
            "internalId",
            "INTERNALID",
            "ENDING",
            "BANNER.WEBP",
        ],
    );
}

#[test]
fn screen_labels_guard_correlation_prevents_extracting_private_configuration() {
    let s = scan(&[(
        "conditional.rpy",
        r#"screen hub():
    use branch("caption", "Welcome")
    use branch("asset", "Background")
    if False:
        use branch("caption", "Disabled")
    text GetTooltip().upper()
    text "WELCOME"
screen branch(kind, value):
    if kind == "caption":
        text value.upper()
        tooltip "See details"
    if kind == "invalid":
        tooltip "Unreachable"
    else:
        add value
"#,
    )]);
    includes(
        &s,
        &["WELCOME", "SEE DETAILS"],
        &["BACKGROUND", "DISABLED", "UNREACHABLE"],
    );
    assert_eq!(
        s.flow.display_keys().collect::<Vec<_>>(),
        ["SEE DETAILS", "WELCOME"]
    );
    assert_eq!(
        s.entries.iter().filter(|e| e.source == "WELCOME").count(),
        1
    );
}

#[test]
fn screen_labels_stop_opaque_recursion_and_protect_controls() {
    let s = scan(&[(
        "opaque.rpy",
        r#"screen hub():
    use channel()
    text GetTooltip().upper()
    text "Title"
    text "config/entry/blue".upper()
    text "View [name]".upper()
    text "Level [XP]".upper()
    text "{}".upper()
    text 'bad.ttf'.upper()
screen channel():
    use channel()
    tooltip "Valid tooltip"
"#,
    )]);
    includes(
        &s,
        &["Title", "VALID TOOLTIP", "LEVEL [XP]"],
        &["CONFIG/ENTRY/BLUE", "VIEW [NAME]", "BAD.TTF"],
    );
    assert!(s.flow.partial + s.flow.unknown > 0);
}
