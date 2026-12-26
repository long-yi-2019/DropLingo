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
