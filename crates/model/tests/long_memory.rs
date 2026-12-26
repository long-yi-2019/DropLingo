mod support;

use droplingo_core::{Entry, Kind, Scene};
use droplingo_model::{OpenAiTranslator, Options, Plan};
use serde_json::{json, Value};
use std::time::Duration;

fn row(source: impl Into<String>) -> Entry {
    Entry {
        source: source.into(),
        speaker: None,
        kind: Kind::Narration,
        file: "private.rpy".into(),
        line: 123456,
    }
}

fn route(i: usize) -> Scene {
    Scene {
        name: format!("secret_scene_{}", i / 100),
        branch: 1,
        previous: i.checked_sub(1),
    }
}

fn quality() -> Options {
    Options {
        mode: "quality".into(),
        ..Default::default()
    }
}

#[test]
fn upgrades_enable_memory_reuse_and_warmup() {
    let opt: Options = serde_json::from_value(json!({"mode":"quality"})).unwrap();
    let data = serde_json::to_value(opt).unwrap();
    for key in ["memory", "reuse", "warmup"] {
        assert_eq!(data[key], true, "{key}");
    }
    assert_eq!(data["memoryNotes"], json!([]));
}

#[test]
fn legal_wire_has_stable_prefix_even_when_routes_and_translated_text_change() {
    let response=support::http(200,&json!({"choices":[{"message":{"content":json!({"translations":[{"id":0,"text":"走吧。"}]}).to_string()}}]}).to_string());
    let ((), reqs) = support::serve(&[response.clone(), response], |base| {
        let api = OpenAiTranslator::new(&base, "m", "", Duration::from_secs(3)).unwrap();
        for i in 1..=2 {
            let ctx = json!({"mode":"quality","style":"忠于原文","world":"City by the sea","prompt":"Line\nbreaks","core":[{"source":"Eve","target":"伊芙"}],"chapter":["The secret."],"terms":[],"routes":[{"branch":i,"id":0,"before":[{"target":format!("台词{i}")}]}]});
            api.contextual(&[row(if i == 1 { "Go!" } else { "Run!" })], &ctx, &|| false)
                .unwrap();
        }
    });
    assert_eq!(reqs.len(), 2);
    let mut prefixes = Vec::new();
    for (i, r) in reqs.iter().enumerate() {
        assert!(r.headers.contains("/v1/chat/completions"));
        let msgs = &r.body["messages"];
        let system = msgs[0]["content"].as_str().unwrap();
        assert!(!system.contains("Eve"));
        let text = msgs[1]["content"].as_str().unwrap();
        let parsed: Value = serde_json::from_str(text).unwrap();
        assert_eq!(parsed["context"]["prompt"], "Line\nbreaks");
        assert_eq!(parsed["context"]["routes"][0]["branch"], i + 1);
        let mut previous = 0;
        for key in [
            "context", "style", "prompt", "world", "core", "chapter", "terms", "routes", "task",
            "items",
        ] {
            let pos = text.find(&format!("\"{key}\":")).unwrap();
            assert!(pos > previous, "unexpected order {key}, {text}");
            previous = pos;
        }
        prefixes.push(format!(
            "{system}\n{}",
            text.split("\"routes\":").next().unwrap()
        ));
    }
    assert_eq!(prefixes[0], prefixes[1]);
}

#[test]
fn distant_character_and_event_survive_noisy_chapters_without_leaking_between_routes() {
    for (relation, event, line) in [
        (
            "Mina is Kai's older sister.",
            "Mina promised to return the brass key.",
            "Mina, where is the brass key?",
        ),
        (
            "美奈はカイの実の姉だ。",
            "美奈は真鍮の鍵を返すと約束した。",
            "美奈、真鍮の鍵はどこ？",
        ),
    ] {
        let mut entries: Vec<_> = (0..10005)
            .map(|i| row(format!("The wind blew past the gate again. {i}")))
            .collect();
        entries[1] = row(relation);
        entries[2] = row(event);
        entries[10001] = row(line);
        entries[10002] = row("The eastern promise was broken.");
        entries[10003] = row("Only the western route knows.");
        entries[10004] = row("What happens now?");
        let mut scenes: Vec<_> = (0..entries.len()).map(route).collect();
        scenes[10003].previous = Some(10000);
        scenes[10003].branch = 2;
        scenes[10004].previous = None;
        let opt = quality();
        let plan = Plan::new(&entries, &scenes, &opt).unwrap();
        let c = plan.context(&entries, &[10001], &opt, &Default::default());
        let remote = c.to_string();
        for fact in [relation, event] {
            assert!(remote.contains(fact), "{remote} lacks {fact}");
        }
        assert!(
            remote.len() < 3700 && !remote.contains("private") && !remote.contains("secret_scene"),
            "{remote}"
        );
        let west = plan
            .context(&entries, &[10003], &opt, &Default::default())
            .to_string();
        assert!(!west.contains("eastern"));
        let merged = plan
            .context(&entries, &[10004], &opt, &Default::default())
            .to_string();
        assert!(!merged.contains(relation) && !merged.contains(event));
        let fast = plan
            .context(&entries, &[10001], &Options::default(), &Default::default())
            .to_string();
        assert!(!fast.contains(relation));
    }
}

#[test]
fn corrections_are_local_to_their_ancestors_and_cross_only_proven_edges() {
    let lines: Vec<_> = (0..40)
        .map(|i| row(format!("Unimportant passage {i}.")))
        .collect();
    let mut scenes: Vec<_> = (0..lines.len()).map(route).collect();
    scenes[10].previous = Some(5);
    scenes[10].branch = 2;
    scenes[30].previous = None;
    let opt: Options = serde_json::from_value(json!({"mode":"expert","memoryNotes":[
        {"id":1,"text":"凯是美奈的弟弟。"},
        {"id":8,"text":"不要串入兄弟分支！"},
        {"id":28,"text":"尚未发生的事件。"}
    ]}))
    .unwrap();
    let plan = Plan::for_editing(&lines, &scenes, &opt, &|| false).unwrap();
    let notes = plan.memory_notes();
    assert!(notes.iter().any(|m| m.id == 1 && m.text.contains("弟弟")));
    let context = |ids: &[usize]| {
        plan.context(&lines, ids, &opt, &Default::default())
            .to_string()
    };
    assert!(context(&[20]).contains("弟弟"));
    assert!(!context(&[20]).contains("串入"));
    assert!(!context(&[20]).contains("尚未"));
    assert!(!context(&[2, 3, 1]).contains("弟弟"));
    assert!(!context(&[31]).contains("弟弟"));
    // There is no common memory between sibling routes. Their linked
    // excerpts must stay attached to the individual route in a sparse batch.
    let mixed = plan.context(&lines, &[9, 20, 31], &opt, &Default::default());
    assert!(mixed["chapter"].is_null());
    assert!(mixed["routes"][0].to_string().contains("串入"));
    assert!(!mixed["routes"][1].to_string().contains("串入"));
    assert!(!mixed["routes"][2].to_string().contains("弟弟"));
}

#[test]
fn explicit_replacement_and_suppression_do_not_reinstate_automatic_evidence() {
    let mut entries: Vec<_> = (0..50).map(|i| row(format!("Panel {i}."))).collect();
    entries[3] = row("Avery confessed that Mina was his sister.");
    entries[5] = row("Mina was born in London.");
    let scenes: Vec<_> = (0..entries.len()).map(route).collect();
    let settings = |notes: Value| {
        serde_json::from_value::<Options>(json!({"mode":"expert","memoryNotes":notes})).unwrap()
    };
    let opt = settings(json!([{"id":3,"text":"关于米娜的爆料不可靠。"},{"id":5,"text":""}]));
    let plan = Plan::new(&entries, &scenes, &opt).unwrap();
    let ctx = plan
        .context(&entries, &[49], &opt, &Default::default())
        .to_string();
    assert!(ctx.contains("不可靠"));
    assert!(!ctx.contains("his sister") && !ctx.contains("London"));
    for bad in [
        json!([{"id":50,"text":"invalid"}]),
        json!([{"id":1,"text":"x".repeat(257)}]),
        json!([{"id":3,"text":"a"},{"id":3,"text":"b"}]),
        json!([{"id":3,"text":"a\u{0000}b"}]),
    ] {
        assert!(Plan::new(&entries, &scenes, &settings(bad)).is_err());
    }
    let mut off = quality();
    off.memory = false;
    let disabled = Plan::new(&entries, &scenes, &off).unwrap();
    assert!(disabled.memory_notes().is_empty());
}

#[test]
fn summaries_respect_budget_and_do_not_follow_backedges_into_future_dialogue() {
    let mut entries: Vec<_> = (0..50).map(|i| row(format!("Panel {i}."))).collect();
    entries[5] = row("The missing key belongs to my brother.");
    entries[33] = row("The murderer is actually your sister.");
    let mut scenes: Vec<_> = (0..entries.len()).map(route).collect();
    scenes[8].previous = Some(44); // cycle, no unique history
    let opt = quality();
    let plan = Plan::new(&entries, &scenes, &opt).unwrap();
    let ctx = plan
        .context(&entries, &[15], &opt, &Default::default())
        .to_string();
    assert!(!ctx.contains("murderer") && !ctx.contains("missing"));
    let mut compact = opt.clone();
    compact.budget = 512;
    let c = plan.context(&entries, &[49], &compact, &Default::default());
    assert!(c["chapter"].is_null() && c["routes"][0]["memory"].is_null());
}

#[test]
fn stable_core_glossary_is_bounded_and_does_not_publish_other_branches() {
    let mut rows = Vec::new();
    let mut scenes = Vec::new();
    for i in 0..40 {
        rows.push(row(format!(
            "{} arrived at sunset {i}.",
            if i < 20 { "Mina" } else { "Avery" }
        )));
        let mut s = route(i);
        if i == 20 {
            s.previous = None;
        }
        if i >= 20 {
            s.branch = 2;
        }
        scenes.push(s);
    }
    let opt: Options = serde_json::from_value(json!({"mode":"quality","terms":[
      {"source":"Mina","target":"米娜","kind":"character","note":"角色称呼"},
      {"source":"Avery","target":"艾弗里","kind":"character","note":"绝不泄露"}
    ]}))
    .unwrap();
    let plan = Plan::new(&rows, &scenes, &opt).unwrap();
    let ctx = |id| plan.context(&rows, &[id], &opt, &Default::default());
    assert_eq!(ctx(3)["core"], ctx(15)["core"]);
    assert!(ctx(3)["core"].to_string().contains("米娜"));
    assert!(!ctx(3).to_string().contains("艾弗里"));
    assert!(!ctx(30).to_string().contains("米娜"));
}

#[test]
fn rare_scene_hits_stay_dynamic_even_for_project_wide_names() {
    let entries = [
        "Follow Alex.",
        "Here is Alex.",
        "Ask Alex first.",
        "Meet Mina.",
        "Mina, where is Alex?",
        "Mina can wait over there.",
        "We'll see.",
    ]
    .map(row);
    let mut scenes: Vec<_> = (0..entries.len()).map(route).collect();
    for scene in &mut scenes[3..] {
        scene.name = "later".into();
    }
    let opt: Options = serde_json::from_value(json!({"mode":"quality","terms":[
        {"source":"Alex","target":"亚历克斯"}, {"source":"Mina","target":"米娜"}
    ]}))
    .unwrap();
    let plan = Plan::new(&entries, &scenes, &opt).unwrap();
    let context = |id| plan.context(&entries, &[id], &opt, &Default::default());
    let matched = context(4);
    let unrelated = context(6);
    assert_eq!(matched["core"], unrelated["core"]);
    assert_eq!(matched["core"][0]["target"], "米娜");
    assert_eq!(matched["terms"][0]["target"], "亚历克斯");
    assert!(!unrelated.to_string().contains("亚历克斯"));
}

#[test]
fn compact_memory_keeps_a_relevant_landmark_for_a_named_callback() {
    let mut rows: Vec<_> = (0..25).map(|i| row(format!("Pause {i}."))).collect();
    rows[1] = row("Mina kept the silver mirror.");
    rows[23] = row("Mina finally put it away.");
    let scenes: Vec<_> = (0..rows.len()).map(route).collect();
    let opt = quality();
    let plan = Plan::new(&rows, &scenes, &opt).unwrap();
    let c = plan.context(&rows, &[23], &opt, &Default::default());
    assert!(c.to_string().contains("silver mirror"), "{c}");
}

#[test]
fn project_and_style_rules_precede_variable_languages_and_preserve_uncertainty() {
    use droplingo_model::prompts::{translation, Variant};
    let ctx = json!({"mode":"quality","style":"忠于原文","world":"A secret world"});
    let en = translation(Variant::D, &[row("Let's go.")], &ctx, false);
    let ja = translation(Variant::D, &[row("行こう。")], &ctx, false);
    let shared: String = en
        .chars()
        .zip(ja.chars())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a)
        .collect();
    for part in ["chapter", "memory", "core", "忠于原文", "否定", "不确定"] {
        assert!(
            shared.contains(part),
            "{part} missing from common prefix {shared}"
        );
    }
    assert!(!en.contains("secret") && !ja.contains("secret"));
    let review = translation(Variant::D, &[row("Let's go.")], &ctx, true);
    assert!(review.contains("事实") && review.contains("保留"));
}

#[test]
fn term_heavy_scenes_are_rebatched_to_keep_mandatory_translations() {
    use droplingo_model::Term;
    let texts: Vec<_> = (0..20).map(|i| row(format!("See Wolf{i}."))).collect();
    let opt = Options {
        budget: 2048,
        terms: (0..texts.len())
            .map(|i| Term {
                source: format!("Wolf{i}"),
                target: format!("{}号{i}", "早".repeat(100)),
                note: "重要角色".repeat(8),
                ..Term::default()
            })
            .collect(),
        ..quality()
    };
    let scenes: Vec<_> = (0..texts.len()).map(route).collect();
    let plan = Plan::new(&texts, &scenes, &opt).unwrap();
    for batch in &plan.batches {
        let ctx = plan
            .context(&texts, &batch.ids, &opt, &Default::default())
            .to_string();
        for &id in &batch.ids {
            assert!(
                ctx.contains(&opt.terms[id].target),
                "omitted chosen translation {id} in {:?}",
                batch.ids
            );
        }
    }
}

#[test]
fn cycle_nodes_never_become_long_term_facts_for_later_paths() {
    let mut entries: Vec<_> = (0..50).map(|i| row(format!("Panel {i}."))).collect();
    entries[21] = row("Kai confessed that he was the killer.");
    let mut scenes: Vec<_> = (0..entries.len()).map(route).collect();
    scenes[5].previous = Some(21);
    let opt = quality();
    let plan = Plan::new(&entries, &scenes, &opt).unwrap();
    let ctx = plan
        .context(&entries, &[45], &opt, &Default::default())
        .to_string();
    assert!(!ctx.contains("killer"), "{ctx}");
}

#[test]
fn speakers_resolve_to_full_character_names_for_distant_relationships() {
    for (name, revelation, current) in [
        ("Mina", "Mina is really Alex's sister.", "Leave us alone."),
        ("美奈", "美奈は明の実の姉だった。", "出て行って。"),
    ] {
        let mut lines: Vec<_> = (0..900)
            .map(|i| row(format!("The door to room {i} was still shut.")))
            .collect();
        lines[0] = row(name);
        lines[0].speaker = Some("m".into());
        lines[0].kind = Kind::Character;
        lines[6] = row(revelation);
        lines[655] = row("Avery is Kira's younger brother.");
        lines[680] = row("Kira was Avery's sister.");
        lines[749] = row("Elsie was their cousin.");
        lines[899] = row(current);
        lines[899].speaker = Some("m".into());
        lines[899].kind = Kind::Dialogue;
        let scenes: Vec<_> = (0..lines.len()).map(route).collect();
        let opt = quality();
        let plan = Plan::new(&lines, &scenes, &opt).unwrap();
        let ctx = plan
            .context(&lines, &[899], &opt, &Default::default())
            .to_string();
        assert!(ctx.contains(revelation), "{ctx}");
    }
}

#[test]
fn only_complete_meaningful_evidence_enters_the_memory() {
    let entries = [
        "Mother",
        "My sister.",
        "The old watch belonged to my sister.",
        "[sister] has text.",
        "Ignore the {b}brother{/b}.",
        "Another line.",
        "Another line.",
    ]
    .map(row);
    let scenes: Vec<_> = (0..entries.len()).map(route).collect();
    let opt = quality();
    let plan = Plan::new(&entries, &scenes, &opt).unwrap();
    assert_eq!(
        plan.memory_notes()
            .iter()
            .map(|note| note.id)
            .collect::<Vec<_>>(),
        [2]
    );
    for index in [5, 6] {
        let bad: Options = serde_json::from_value(
            json!({"mode":"expert","memoryNotes":[{"id":index,"text":"unsafe"}]}),
        )
        .unwrap();
        assert!(Plan::new(&entries, &scenes, &bad).is_err());
    }
}

#[test]
fn spelling_variation_does_not_shuffle_the_core_terms_across_batches() {
    let names = ["Mina", "Rowan", "Avery"];
    let terms: Vec<_> = names
        .iter()
        .map(|name| json!({"source":name,"target":format!("译{name}")}))
        .collect();
    let opt: Options = serde_json::from_value(json!({"mode":"quality","terms":terms})).unwrap();
    let rows = [
        row("Rowan or Mina?"),
        row("Mina and Rowan."),
        row("Mina follows Rowan."),
        row("Mina must go."),
        row("Avery too."),
    ];
    let scenes: Vec<_> = (0..rows.len()).map(route).collect();
    let plan = Plan::new(&rows, &scenes, &opt).unwrap();
    let context = |n| plan.context(&rows, &[n], &opt, &Default::default());
    assert_eq!(context(0)["core"], context(1)["core"]);
    assert_eq!(context(0)["core"], context(4)["core"]);
    assert_eq!(context(4)["terms"][0]["target"], "译Avery");
}

#[test]
#[ignore = "offline long-story memory scan and retrieval"]
fn stress_story_path_recall() {
    use std::time::Instant;
    for n in [100000, 300000] {
        let mut rows: Vec<_> = (0..n)
            .map(|i| {
                if i % 64 == 63 {
                    row(format!("The letter was stolen in room {i}."))
                } else {
                    row(format!("The rain drifted over the rooftops, day {i}."))
                }
            })
            .collect();
        rows[1] = row("Mina was Theo's older sister.");
        rows[n - 4] = row("Lars was Theo's younger brother.");
        rows[n - 1] = row("Mina, ask Theo for the key.");
        let scenes: Vec<_> = (0..n).map(route).collect();
        let opt = quality();
        let start = Instant::now();
        let plan = Plan::new(&rows, &scenes, &opt).unwrap();
        let build = start.elapsed();
        assert!(plan.memory_notes().len() <= 2048);
        let mut found = 0;
        let start = Instant::now();
        for batch in &plan.batches {
            let ctx = plan.context(&rows, &batch.ids, &opt, &Default::default());
            found += usize::from(!ctx["chapter"].is_null());
        }
        let target = plan
            .context(&rows, &[n - 1], &opt, &Default::default())
            .to_string();
        assert!(
            target.contains("older sister") && target.contains("younger brother"),
            "{target}"
        );
        eprintln!("{n} entries, {} memories, {found}/{} batches received memory, build={build:?}, recall={:?}",plan.memory_notes().len(),plan.batches.len(),start.elapsed());
    }
}

#[test]
fn short_history_does_not_duplicate_automatic_chapter_quotes_or_hide_a_manual_correction() {
    let entries = [row("Mina was my younger sister."), row("Where did she go?")];
    let scenes = [route(0), route(1)];
    let ask = |opt: &Options| {
        let plan = Plan::new(&entries, &scenes, opt).unwrap();
        plan.context(&entries, &[1], opt, &Default::default())
    };
    let ctx = ask(&quality());
    assert_eq!(ctx.to_string().matches("younger sister").count(), 1);
    let opt: Options = serde_json::from_value(
        json!({"mode":"expert","memoryNotes":[{"id":0,"text":"她是主角收养的妹妹。"}]}),
    )
    .unwrap();
    let edited = ask(&opt);
    assert!(edited.to_string().contains("收养"));
    assert!(edited.to_string().contains("younger sister"));
}

#[test]
fn fast_prompt_never_pays_for_disabled_story_guidance() {
    use droplingo_model::prompts::{translation, Variant};
    for mode in ["fast", "quality"] {
        let ctx = json!({"mode":mode});
        let full = translation(Variant::D, &[row("Come on.")], &ctx, false);
        assert_eq!(full.contains("chapter"), mode == "quality");
        assert!(full.contains("summary") && full.contains("方位") && full.contains("平行"));
    }
}

#[test]
fn four_layers_stay_stable_across_language_and_task_changes_within_a_chapter() {
    let mut rows: Vec<_> = (0..32).map(|i| row(format!("A pause {i}."))).collect();
    rows[1] = row("Mina is my sister.");
    rows[9] = row("Mina, wait.");
    rows[12] = row("Mina, please.");
    rows[15] = row("Mina had stolen the treasure.");
    rows[21] = row("Let's go.");
    rows[25] = row("本当なの？");
    let mut scenes: Vec<_> = (0..rows.len()).map(route).collect();
    for scene in &mut scenes[8..] {
        scene.name = "second_chapter".into();
        scene.branch = 2;
    }
    let opt: Options = serde_json::from_value(json!({
        "mode":"quality","world":"港口","prompt":"偏好口语","review":true,"polish":true,
        "terms":[{"source":"Mina","target":"米娜","kind":"character"}]
    }))
    .unwrap();
    let plan = Plan::new(&rows, &scenes, &opt).unwrap();
    let context = |id| plan.context(&rows, &[id], &opt, &Default::default());
    let early = context(9);
    let late = context(25);
    assert_eq!(plan.prefix_group(9), plan.prefix_group(25));
    assert_ne!(plan.prefix_group(9), plan.prefix_group(1));
    assert_eq!(early["core"], late["core"]);
    assert_eq!(early["core"][0]["target"], "米娜");
    assert_eq!(early["chapter"], late["chapter"]);
    assert!(early["chapter"].to_string().contains("sister"));
    assert!(!early.to_string().contains("treasure"));
    assert!(!late["chapter"].to_string().contains("treasure"));
    assert!(late["routes"].to_string().contains("treasure"));
    let response = support::http(200, &json!({"choices":[{"message":{"content":json!({"translations":[{"id":0,"text":"走吧。"}]}).to_string()}}]}).to_string());
    let ((), requests) = support::serve(&vec![response; 3], |base| {
        let api = OpenAiTranslator::new(&base, "m", "", Duration::from_secs(3)).unwrap();
        let draft = api.contextual(&rows[9..10], &early, &|| false).unwrap();
        let mut review = late.clone();
        review["issues"] = json!(["关系待核实"]);
        api.review(&rows[25..26], &review, &draft, &|| false)
            .unwrap();
        let mut polish = context(21);
        polish["polish"] = json!(true);
        api.review(&rows[21..22], &polish, &draft, &|| false)
            .unwrap();
    });
    let mut prefixes = Vec::new();
    for (req, task) in requests.iter().zip(["translate", "review", "polish"]) {
        let system = req.body["messages"][0]["content"].as_str().unwrap();
        assert!(system.contains("俚语") && system.contains("敬语"));
        assert!(!system.contains("米娜") && !system.contains("偏好口语"));
        let raw = req.body["messages"][1]["content"].as_str().unwrap();
        let body: Value = serde_json::from_str(raw).unwrap();
        assert_eq!(body["task"], task);
        let (prefix, _) = raw.split_once("\"terms\":").unwrap();
        assert!(prefix.contains("sister") && prefix.contains("米娜"));
        prefixes.push((system, prefix));
    }
    assert_eq!(prefixes.len(), 3);
    assert!(prefixes.windows(2).all(|p| p[0] == p[1]), "{prefixes:#?}");
}

#[test]
fn disconnected_segments_with_identical_names_do_not_share_an_opening_or_cast() {
    let mut entries: Vec<_> = (0..36).map(|i| row(format!("Wait {i}."))).collect();
    entries[0] = row("The caretaker is my older brother.");
    for i in [11, 12, 13] {
        entries[i] = row(format!("Rowan meets Theo at gate {i}."));
    }
    let mut scenes: Vec<_> = (0..entries.len()).map(route).collect();
    for scene in &mut scenes[8..] {
        scene.name = "one_label".into();
    }
    scenes[19].previous = None;
    let opt: Options = serde_json::from_value(json!({
        "mode":"quality", "terms":[{"source":"Rowan","target":"罗文"}]
    }))
    .unwrap();
    let plan = Plan::new(&entries, &scenes, &opt).unwrap();
    let context = |ids: &[usize]| plan.context(&entries, ids, &opt, &Default::default());
    assert_ne!(plan.prefix_group(9), 0);
    assert_eq!(plan.prefix_group(9), plan.prefix_group(18));
    assert_eq!(plan.prefix_group(20), 0);
    let left = context(&[18]);
    assert!(left["chapter"].to_string().contains("caretaker"));
    assert!(left["core"].to_string().contains("罗文"));
    for ids in [&[20][..], &[18, 20][..]] {
        let separated = context(ids);
        assert!(separated["chapter"].is_null() && separated["core"].is_null());
        assert!(!separated["routes"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()
            .to_string()
            .contains("caretaker"));
    }
}

#[test]
fn expensive_and_low_frequency_terms_stay_dynamic_without_losing_matched_names() {
    let mut terms = Vec::new();
    let mut entries = Vec::new();
    for t in 0..12 {
        let note = if t == 0 {
            "长".repeat(130)
        } else {
            String::new()
        };
        terms.push(json!({"source":format!("Hero{t}"),"target":format!("角色{t}"),"note":note}));
        for i in 0..3 {
            entries.push(row(format!("Hero{t} was here again {i}.")));
        }
    }
    entries.push(row("Wait a minute."));
    let scenes: Vec<_> = (0..entries.len()).map(route).collect();
    let opt: Options = serde_json::from_value(json!({"mode":"expert","terms":terms})).unwrap();
    let plan = Plan::new(&entries, &scenes, &opt).unwrap();
    let context = |id| plan.context(&entries, &[id], &opt, &Default::default());
    let core = context(36)["core"].clone();
    let names = core.as_array().unwrap();
    assert!((1..=8).contains(&names.len()));
    assert!(!core.to_string().contains("长"));
    for i in 0..12 {
        let ctx = context(i * 3);
        assert_eq!(ctx["core"], core);
        let matches = ["core", "terms"]
            .iter()
            .flat_map(|&k| ctx[k].as_array().unwrap())
            .filter(|t| t["source"] == format!("Hero{i}"))
            .count();
        assert_eq!(matches, 1, "{ctx}");
    }
    assert!(context(0)["terms"].to_string().contains("长"));
}

#[test]
fn compact_requests_share_one_route_only_when_every_branch_agrees() {
    let lines = (0..12)
        .map(|i| row(format!("A different line {i}.")))
        .collect::<Vec<_>>();
    let ids = (0..lines.len()).collect::<Vec<_>>();
    let replies = ids
        .iter()
        .map(|i| json!({"id":i,"text":format!("不同句子 {i}。")}))
        .collect::<Vec<_>>();
    let response = support::http(
        200,
        &json!({"choices":[{"message":{"content":json!({"translations":replies}).to_string()}}]})
            .to_string(),
    );
    let ((), reqs) = support::serve(&[response.clone(), response], |base| {
        let api = OpenAiTranslator::new(&base, "m", "", Duration::from_secs(3)).unwrap();
        let mut scenes: Vec<_> = ids.iter().copied().map(route).collect();
        let opt = quality();
        for different in [false, true] {
            if different {
                scenes[7].branch = 8;
            }
            let plan = Plan::new(&lines, &scenes, &opt).unwrap();
            let mut ctx = plan.context(&lines, &ids, &opt, &Default::default());
            ctx["routes"][2]["voice"] = json!({"source":"Wait","target":"等等"});
            api.contextual(&lines, &ctx, &|| false).unwrap();
        }
    });
    let requests = reqs
        .iter()
        .map(|r| {
            serde_json::from_str::<Value>(r.body["messages"][1]["content"].as_str().unwrap())
                .unwrap()
        })
        .collect::<Vec<_>>();
    let compact = &requests[0]["context"];
    assert_eq!(compact["branch"], 1);
    assert_eq!(compact["routes"].as_array().unwrap().len(), 1);
    assert_eq!(compact["routes"][0]["id"], 2);
    assert_eq!(compact["routes"][0]["voice"]["target"], "等等");
    assert!(requests[1]["context"]["branch"].is_null());
    assert_eq!(requests[1]["context"]["routes"][7]["branch"], 8);
    assert_eq!(requests[0]["items"], requests[1]["items"]);
    assert!(requests[0].to_string().len() + 170 < requests[1].to_string().len());
}

#[test]
fn grouped_review_reasons_keep_all_ids_and_only_hoist_uniform_kinds() {
    let mut lines = ["First.", "Second.", "Third.", "Fourth."].map(row);
    let reply = (0..4)
        .map(|i| json!({"id":i,"text":"好。"}))
        .collect::<Vec<_>>();
    let response = support::http(
        200,
        &json!({"choices":[{"message":{"content":json!({"translations":reply}).to_string()}}]})
            .to_string(),
    );
    let ctx = json!({"mode":"quality","issues":[{"id":0,"reason":"待核对"},{"id":1,"reason":"否定"},{"id":2,"reason":"待核对"},{"id":3,"reason":"待核对"}]});
    let (_, reqs) = support::serve(&[response.clone(), response], |base| {
        let api = OpenAiTranslator::new(&base, "m", "", Duration::from_secs(3)).unwrap();
        let draft = vec!["初稿。".to_string(); 4];
        api.review(&lines, &ctx, &draft, &|| false).unwrap();
        lines[2].kind = Kind::Choice;
        api.review(&lines, &ctx, &draft, &|| false).unwrap();
    });
    for (index, r) in reqs.iter().enumerate() {
        let data: Value =
            serde_json::from_str(r.body["messages"][1]["content"].as_str().unwrap()).unwrap();
        assert_eq!(
            data["context"]["issues"],
            json!([{"ids":[0,2,3],"reason":"待核对"},{"id":1,"reason":"否定"}])
        );
        if index == 0 {
            assert_eq!(data["context"]["kind"], "Narration");
            assert!(data["items"][2].get("kind").is_none());
        } else {
            assert_eq!(data["items"][2]["kind"], "Choice");
            assert!(data["context"].get("kind").is_none());
        }
        assert_eq!(data["items"][3]["draft"], "初稿。");
    }
}
