mod support;

use droplingo_core::{Entry, Kind, CANCELLED};
use droplingo_model::{analysis_calls, candidates, OpenAiTranslator, MAX_CANDIDATES};
use serde_json::{json, Value};
use std::cell::Cell;
use std::collections::HashSet;
use std::time::{Duration, Instant};
use support::{http, serve};

fn line(source: &str) -> Entry {
    Entry {
        source: source.into(),
        file: "private/script.rpy".into(),
        line: 1234,
        kind: Kind::Dialogue,
        speaker: None,
    }
}

fn reply(terms: Value, world: &str) -> String {
    let result = json!({"terms": terms, "world": world});
    http(
        200,
        &json!({"choices":[{"message":{"content":result.to_string()},"finish_reason":"stop"}]})
            .to_string(),
    )
}

fn model(base: &str) -> OpenAiTranslator {
    OpenAiTranslator::new(base, "mock", "", Duration::from_secs(3)).unwrap()
}

fn payload(req: &support::Request) -> Value {
    assert!(req.headers.contains("/v1/chat/completions"));
    let data = req.body["messages"][1]["content"].as_str().unwrap();
    assert!(!data.contains("script.rpy"));
    assert!(data.len() < 32768);
    serde_json::from_str(data).unwrap()
}

#[test]
fn analysis_grounds_a_name_found_only_between_excerpts() {
    let mut rows = vec![line("..."); 10000];
    rows[307] = line(&format!("{} went to Moonport.", " ".repeat(200)));
    rows[308] = line("return to Moonport!");
    let answer = reply(
        json!([{"kind":"term","source":"Moonport","target":"月港"}]),
        "",
    );
    let (result, requests) = serve(&[answer], |base| model(&base).analyze(&rows, &|| false));
    let (terms, _) = result.unwrap();
    assert_eq!(terms[0].target, "月港");
    let data = payload(&requests[0]);
    assert_eq!(data["candidates"][0]["source"], "Moonport");
    assert_eq!(data["candidates"][0]["count"], 2);
    assert!(data["candidates"][0]["context"]
        .as_str()
        .unwrap()
        .contains("to Moonport"));
}

#[test]
fn analysis_rejects_terms_grounded_only_inside_controls() {
    let rows = [line("go to [Secret] {image=Hidden} %(Private)s.")];
    let answer = reply(
        json!([
            {"kind":"term","source":"Secret","target":"秘密"},
            {"kind":"term","source":"Hidden","target":"隐匿"},
            {"kind":"term","source":"Private","target":"私密"}
        ]),
        "",
    );
    let (result, _) = serve(&[answer], |base| model(&base).analyze(&rows, &|| false));
    assert!(result.is_err());
}

fn cast(index: usize) -> Entry {
    Entry {
        kind: Kind::Character,
        speaker: Some(format!("id{index}")),
        ..line(&format!("Hero {index}"))
    }
}

#[test]
fn batches_merge_conflicting_translations_and_compact_the_world() {
    let mut entries = (0..33).map(cast).collect::<Vec<_>>();
    entries.push(line("Moonport"));
    let first = reply(
        json!([
            {"kind":"term","source":"Moonport","target":"月港","alternatives":["月港","月之港"]},
            {"kind":"term","source":"Hero 0","target":"勇者 0"}
        ]),
        "海滨小镇。",
    );
    let second = reply(
        json!([
            {"kind":"term","source":"Moonport","target":"新月港","alternatives":["月之港"],"note":"地名"},
            {"kind":"character","source":"Hero 32","target":"勇者 32"}
        ]),
        &format!("海滨小镇。飞船已普及。{}", "天气晴朗。".repeat(150)),
    );
    let (result, requests) = serve(&[first, second], |base| {
        model(&base).analyze(&entries, &|| false)
    });
    let (terms, world) = result.unwrap();
    assert_eq!(requests.len(), 2);
    assert_eq!(terms.len(), 3);
    let port = terms.iter().find(|t| t.source == "Moonport").unwrap();
    assert_eq!(port.target, "月港");
    assert_eq!(port.alternatives, ["月之港", "新月港"]);
    assert_eq!(port.note, "地名");
    assert_eq!(
        terms.iter().find(|t| t.source == "Hero 0").unwrap().kind,
        "character"
    );
    assert_eq!(world, "海滨小镇。飞船已普及。天气晴朗。");
    assert!(payload(&requests[1])["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c["source"] == "Hero 32"));
}

#[test]
fn candidates_use_cast_dialogue_and_visible_english_and_japanese_occurrences() {
    let mut first = line("葵");
    first.kind = Kind::Character;
    first.speaker = Some("aoi".into());
    let mut speech = line("先輩、切符をどうぞ。");
    speech.speaker = first.speaker.clone();
    let mut entries = vec![first, speech];
    for _ in 0..3 {
        entries.push(line(
            "[bag['Raven']] {color=Iris}葵{/color}は王都のルナベルへ。",
        ));
        entries.push(line("the beacon at Silver Moon Academy. %(Beacon)s"));
    }
    let (result, requests) = serve(&[reply(json!([]), "")], |base| {
        model(&base).analyze(&entries, &|| false)
    });
    result.unwrap();
    let data = payload(&requests[0]);
    let found = data["candidates"]
        .as_array()
        .expect("must send local shortlist");
    assert_eq!(found[0]["source"], "葵");
    assert_eq!(found[0]["count"], 4);
    assert_eq!(found[0]["context"], "先輩、切符をどうぞ。");
    for name in ["Silver Moon Academy", "王都", "ルナベル", "beacon"] {
        assert_eq!(
            found
                .iter()
                .filter(|c| c["source"] == name && c["count"] == 3)
                .count(),
            1,
            "{name}"
        );
    }
    for noise in ["Raven", "Iris", "Beacon", "the", "aoi", "bag"] {
        assert!(!found.iter().any(|c| c["source"] == noise), "{noise}");
    }
}

#[test]
fn malformed_controls_partial_words_and_numbers_do_not_ground_terms() {
    let entries = [line("Princess 17..."), line("[Hidden")];
    let response = reply(
        json!([
            {"kind":"term","source":"Prince","target":"王子"},
            {"kind":"term","source":"17","target":"17"},
            {"kind":"term","source":"Hidden","target":"藏匿"},
            {"kind":"term","source":"...","target":"……"}
        ]),
        "",
    );
    let (result, _) = serve(&[response], |base| {
        model(&base).analyze(&entries, &|| false)
    });
    assert!(result.is_err());
}

#[test]
fn truncating_context_or_an_excerpt_cannot_create_a_name() {
    for prefix in [" ".repeat(154), format!("Marin{}", " ".repeat(69))] {
        let entries = [line(&format!("{prefix}Princess!"))];
        let response = reply(
            json!([{"kind":"term","source":"Prince","target":"王子"}]),
            "",
        );
        let (result, _) = serve(&[response], |base| {
            model(&base).analyze(&entries, &|| false)
        });
        assert!(result.is_err(), "a cropped Princess must not become Prince");
    }
}

#[test]
fn invalid_later_round_does_not_return_a_partial_glossary_or_reuse_prior_evidence() {
    let entries: Vec<_> = (0..33).map(cast).collect();
    let valid = reply(
        json!([{"kind":"character","source":"Hero 0","target":"勇者 0"}]),
        "",
    );
    let (result, requests) = serve(&[valid.clone(), valid], |base| {
        model(&base).analyze(&entries, &|| false)
    });
    assert_eq!(requests.len(), 2);
    assert!(!payload(&requests[1]).to_string().contains("Hero 0"));
    assert!(result.is_err());
}

#[test]
fn analysis_cost_is_bounded_and_all_shortlisted_terms_are_sent_once() {
    let entries = (0..2200).map(cast).collect::<Vec<_>>();
    let local = candidates(&entries, &|| false).unwrap();
    assert_eq!(local.len(), MAX_CANDIDATES);
    assert_eq!(local, candidates(&entries, &|| false).unwrap());
    assert_eq!(analysis_calls(0), 1);
    let responses = vec![reply(json!([]), ""); 16];
    let (result, requests) = serve(&responses, |base| model(&base).analyze(&entries, &|| false));
    result.unwrap();
    assert_eq!(requests.len(), analysis_calls(local.len()));
    assert_eq!(requests.len(), 16);
    let mut sent = HashSet::new();
    let mut total = 0;
    for request in &requests {
        let data = payload(request);
        total += data.to_string().len();
        for candidate in data["candidates"].as_array().unwrap() {
            assert!(sent.insert(candidate["source"].as_str().unwrap().to_owned()));
        }
    }
    assert_eq!(sent.len(), local.len());
    assert!(local.iter().all(|c| sent.contains(&c.source)));
    eprintln!(
        "{} candidates, {} requests, {total} user-message bytes",
        local.len(),
        requests.len()
    );
}

#[test]
fn cancellation_stops_discovery_before_any_model_request() {
    let count = Cell::new(0);
    let entries = vec![line("宮殿へ。"); 8000];
    let (result, sent) = serve(&[], |base| {
        model(&base).analyze(&entries, &|| {
            count.set(count.get() + 1);
            count.get() > 5
        })
    });
    assert_eq!(result.unwrap_err(), CANCELLED);
    assert!(sent.is_empty());
}

#[test]
fn no_charge_when_no_usable_candidates_or_excerpts_remain() {
    let entries = [line(&"x".repeat(10000)), line("   ")];
    let (result, requests) = serve(&[reply(json!([]), "")], |base| {
        model(&base).analyze(&entries, &|| false)
    });
    assert_eq!(result.unwrap(), (vec![], String::new()));
    assert!(requests.is_empty());
}

#[test]
#[ignore = "offline long-project scan, run explicitly"]
fn scans_100k_and_300k_rows_including_late_terms_despite_generated_vocabulary() {
    for size in [100_000, 300_000] {
        let mut entries = (0..size)
            .map(|i| line(&format!("Beacon{i} at Moonport. [Secret]")))
            .collect::<Vec<_>>();
        for row in &mut entries[size - 51..size - 1] {
            *row = line("星霜宮のセレスタへ。");
        }
        entries[size - 1] = cast(7);
        let start = Instant::now();
        let found = candidates(&entries, &|| false).unwrap();
        eprintln!(
            "{size} rows in {:?}, {} candidates",
            start.elapsed(),
            found.len()
        );
        assert_eq!(found[0].source, "Hero 7");
        for (name, count) in [("星霜宮", 50), ("セレスタ", 50), ("Moonport", size - 51)] {
            assert_eq!(
                found.iter().find(|c| c.source == name).unwrap().count,
                count
            );
        }
        assert!(found
            .iter()
            .all(|c| c.source != "Secret" && !c.context.contains("Secret")));
        assert!(found.len() <= MAX_CANDIDATES);
    }
}

/// The reference lists count complete names and named objects once. Component
/// words of a multiword name, pronouns and generic nouns count as extra hits.
/// These small hand-written fixtures measure local discovery only, before AI.
#[test]
fn bilingual_shortlist_recall_and_extra_hits_before_ai_filtering() {
    let cases: [(&str, &[&str], &[&str]); 2] = [
        (
            "en",
            &[
                "Marin",
                "Tess",
                "Have you seen Marin's chart?",
                "At Greyhaven Station? Tess, wait!",
                "We sail at dawn for Lake Aster.",
                "They hid a sunstone in [vault].",
                "Tess sent the sunstone to Greyhaven Station.",
                "Captain Orrin said you knew the passphrase.",
                "Did [Captain] use that passphrase too?",
                "Meet me at Old Reed Harbor.",
                "Astrid's ship is on the horizon.",
                "Take the chart to {color=Indigo}Vesper{/color}, and hurry!",
                "Do you still hear the bell at Lake Aster?",
            ],
            &[
                "Marin",
                "Tess",
                "Greyhaven Station",
                "Lake Aster",
                "sunstone",
                "Captain Orrin",
                "Old Reed Harbor",
                "Astrid",
                "Vesper",
            ],
        ),
        (
            "ja",
            &[
                "ミオ",
                "秋",
                "ミオさん、星環市へ行くの？",
                "星環市はこの先です。",
                "船長、ルシアを見ましたか。",
                "ルシアなら王都の東門にいる。",
                "王都の地下で封印石を拾った。",
                "封印石はナイト・ベルの鍵だ。",
                "銀星号が港に着きました。",
                "アオイ、銀星号に乗ろう。",
                "次は{color=White}白夜塔{/color}です。",
                "[port]でセレナを待とう。",
            ],
            &[
                "ミオ",
                "秋",
                "星環市",
                "船長",
                "ルシア",
                "王都",
                "封印石",
                "ナイト・ベル",
                "銀星号",
                "アオイ",
                "白夜塔",
                "セレナ",
            ],
        ),
    ];
    for (language, script, reference) in cases {
        let mut entries = script.iter().map(|s| line(s)).collect::<Vec<_>>();
        entries[0].kind = Kind::Character;
        entries[1].kind = Kind::Character;
        let found = candidates(&entries, &|| false).unwrap();
        let actual: HashSet<_> = found.iter().map(|c| c.source.as_str()).collect();
        let expected: HashSet<_> = reference.iter().copied().collect();
        let hit = actual.intersection(&expected).count();
        let mut extra: Vec<_> = actual.difference(&expected).collect();
        let mut missed: Vec<_> = expected.difference(&actual).collect();
        extra.sort();
        missed.sort();
        eprintln!(
            "{language} recall {hit}/{}, precision {hit}/{}, {} extra {extra:?}, missed {missed:?}",
            expected.len(),
            actual.len(),
            extra.len()
        );
        assert!(hit * 5 >= expected.len() * 4, "recall below 80%");
        assert!(hit * 4 >= actual.len() * 3, "precision below 75%");
        assert!(actual.is_disjoint(&HashSet::from([
            "At", "We", "Do", "Indigo", "White", "vault", "port"
        ])));
    }
}
