//! Analysis must not discard a display containing any potentially visible prose.
use droplingo_core::Game;
use serde_json::Value;
use std::{
    fs,
    sync::atomic::{AtomicUsize, Ordering},
};

fn report(src: &str) -> Value {
    static N: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!(
        "types-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&root).unwrap();
    let file = root.join("game/script.rpy");
    fs::create_dir(root.join("game")).unwrap();
    fs::write(&file, src).unwrap();
    let scan = Game::open(&root).unwrap().scan().unwrap();
    fs::remove_file(file).unwrap();
    fs::remove_dir(root.join("game")).unwrap();
    fs::remove_dir(root).unwrap();
    serde_json::to_value(scan.flow.translation_state(None)).unwrap()
}
fn at(r: &Value, line: u64) -> &Value {
    r["findings"]
        .as_array()
        .and_then(|a| a.iter().find(|f| f["line"] == line))
        .unwrap_or_else(|| panic!("no finding for {line}: {r}"))
}
#[test]
fn values_include_scalars_containers_and_opaque_data() {
    let s = report(
        r#"default gems = 0
label award:
    $ gems += 1
screen stats():
    $ rate = 0.75
    $ costs = {"slot": {"coin": 10}}
    $ ready = True
    $ hidden = external()
    text "{size=-10}[gems]"
    text "[rate]"
    text "[ready]"
    text "[hidden]"
    text _("[{p}]").format(p=costs["slot"]["coin"])
    $ pages = [4, 7]
    text pages[1]
    text "Only [gems] left!"
"#,
    );
    assert_eq!(s["skipped"], 4, "{s}");
    for i in [9, 10, 13, 15] {
        assert_eq!(at(&s, i)["kind"], "skip");
    }
    for i in [11, 12, 16] {
        assert_ne!(at(&s, i)["kind"], "skip");
    }
    assert!(at(&s, 11)["valueType"].as_str().unwrap().contains("布尔"));
    assert_eq!(s["sites"], 7);
}
#[test]
fn bounded_counts_range_and_conversions() {
    let s = report(
        r#"default stars = 3
label trade:
    $ stars -= 1
screen shelf():
    for page in range(1, 11):
        text "[page]"
    $ compact = str(stars)
    text "[compact]/9"
    $ coins = int(external())
    text "[coins]"
    $ total = 3 * stars
    text "[total]"
    $ bid = "Cost: %d" % stars
    text "[bid]"
    $ display = f"{stars} days left"
    text "[display]"
"#,
    );
    assert_eq!(s["skipped"], 4, "{s}");
    for i in [6, 8, 10, 12] {
        assert_eq!(at(&s, i)["kind"], "skip");
    }
    for i in [14, 16] {
        assert_eq!(at(&s, i)["kind"], "risk");
    }
}
#[test]
fn never_filter_unproven_values_or_prose() {
    let s = report(
        r#"screen hud():
    $ count = some_call(42)
    text "[count]"
    $ worth = 17 if a else mystery()
    text "[worth]"
    $ table = {"price":1}
    $ table["price"] = "Free"
    text table["price"]
    text "Price: [worth]"
    $ bits = [1, "Wait"]
    text bits[unknown]
"#,
    );
    assert_eq!(s["skipped"], 0, "{s}");
}

#[test]
fn player_inputs_prompts_fixed_names_and_nonempty_overrides() {
    let s = report(
        r#"label name:
    $ alias = renpy.input("Your name")
    $ alias = alias.strip()
    if not alias:
        $ alias = "Eli"
    $ player = Character(alias)
    $ fixed = Character("Vendor")
    $ alternate = renpy.call_screen("input", prompt="Who?")
    $ mixed = alias if use_name else "Guest"
screen info():
    text "[alias]"
    text "[player]"
    text "[fixed]"
    text "[alternate]"
    text "[mixed]"
    text "Welcome [player]!"
"#,
    );
    for i in [11, 12, 14] {
        assert_eq!(at(&s, i)["kind"], "skip");
        assert!(at(&s, i)["origin"].as_str().unwrap().contains("玩家"));
    }
    for i in [13, 15, 16] {
        assert_ne!(at(&s, i)["kind"], "skip");
    }
}
#[test]
fn narrow_parameters_by_call_and_local_facts() {
    let s = report(
        r#"label start:
    $ renpy.show_screen("popup", val="DODGE")
    $ renpy.show_screen("popup", val=max(1, int(damage)), style="strong")
screen popup(val, style=None):
    if style == "strong":
        text "[val]"
    else:
        text "[val]"
    text "[val]"
screen hint():
    $ result = 1 if success else "Gone"
    if success:
        text "[result]"
    text "[result]"
"#,
    );
    for i in [6, 13] {
        assert_eq!(at(&s, i)["kind"], "skip", "line {i}");
    }
    for i in [8, 9, 14] {
        assert_eq!(at(&s, i)["kind"], "risk", "line {i}");
    }
    assert!(at(&s, 9)["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "DODGE"));
}
#[test]
fn guard_quantity_and_enum_are_not_name_heuristics() {
    let s = report(
        r#"default code = "A"
label change:
    $ code = "B"
screen info():
    $ x = globals().get("prefix" + key, 0)
    if x > 0:
        text "[x]"
    text "[x]"
    text "[code]"
    $ unknown = plugin()
    text "[unknown]"
    $ label = "MAX" if full else 3
    text "Capacity: [label]"
"#,
    );
    assert_eq!(at(&s, 7)["kind"], "skip");
    for i in [8, 9, 11, 13] {
        assert_ne!(at(&s, i)["kind"], "skip");
    }
    assert_eq!(at(&s, 9)["valueType"], "有限枚举");
}
#[test]
fn never_exclude_translation_mixed_with_dynamic_format() {
    let s = report(
        r#"label trace:
    $ renpy.notify("Limit %d items" % maximum)
    $ renpy.notify("%s" % external())
screen shop():
    $ x = "MISS" if missed else damage
    text "[x]"
    $ effect = f"+ {points} XP"
    text "[effect]"
    $ info = f"{progress}%"
    text "[info]"
"#,
    );
    for i in [2, 6, 8] {
        assert_eq!(at(&s, i)["kind"], "risk");
    }
    assert_eq!(at(&s, 3)["kind"], "review");
    assert_ne!(at(&s, 10)["kind"], "skip");
}

#[test]
fn shadowing_mutation_and_backedges_stay_visible() {
    let s = report(
        r#"screen store(int):
    $ d = {}
    $ d["price"] = "Free"
    $ amount = d.get("price",0)
    text "[amount]"
    $ n = int(2)
    text "[n]"
    $ x = 0
    for i in range(2):
        text "[x]"
        $ x = "MISS"
    $ open = dict(plugin())
    $ cost = open.get("x", 0)
    text "[cost]"
"#,
    );
    assert_eq!(s["skipped"], 0, "{s}");
}
#[test]
fn numeric_map_fallback_and_calls_are_bounded() {
    let s = report(
        r#"init python:
    table = {"common": 10, "rare": 20}
    def block():
        return random.randint(4, 8)
default xp = 1
label pos:
    $ xp += table.get(key,0)
screen stats():
    $ x = block()
    text "[x]"
    text "[xp]"
    $ alias = renpy.input("Code?")
    if use_guest:
        $ alias = "Unknown user"
    text "[alias]"
"#,
    );
    assert_eq!(s["skipped"], 2, "{s}");
    assert_ne!(at(&s, 15)["kind"], "skip");
}

#[test]
fn preserve_fallback_text_and_reject_aliased_mutation() {
    let s = report(
        r#"screen shelf():
    $ d = {"base": 5}
    $ a = d
    $ a["base"] = "Free"
    $ x = d["base"]
    text "[x]"
    $ other = {}
    text other.get("message", "Thanks")
"#,
    );
    assert_eq!(s["skipped"], 0);
    assert_eq!(s["lookup"], 1, "{s}");
}
#[test]
fn isolate_partial_sources_and_bound_traces() {
    let s = report(
        r#"screen hud():
    $ tier = "Novice" if beginner else "Veteran"
    $ n = 1 if good else unknown()
    text "[n]"
    $ x = "MISS" if fail else 12
    text "[x]"
    $ rate = int("1")
    text "[rate] XP"
    $ who = renpy.input("Name")
    text "Welcome, [who]!"
    $ r = {"price": 1, **external}
    text r["price"]
"#,
    );
    assert_eq!(s["skipped"], 0);
    assert!(at(&s, 6)["valueType"].as_str().unwrap().contains("数值"));
    assert!(at(&s, 6)["reason"].as_str().unwrap().contains("文字"));
}

#[test]
fn screen_keywords_and_direct_store_writes_override_numeric_defaults() {
    let s = report(
        r#"default counter = 1
default amount = 2
screen tooltip():
    text "[counter]"
    text "[amount]"
label start:
    $ store.amount = "Unknown price"
    $ renpy.show_screen("tooltip", counter="Wait")
"#,
    );
    assert_eq!(s["skipped"], 0, "{s}");
}
