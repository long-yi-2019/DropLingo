use droplingo_core::{Entry, Kind, Scene};
use droplingo_model::{Options, Plan, Term};
use serde_json::json;
use std::collections::HashMap;

fn line(text: &str, speaker: &str) -> Entry {
    Entry {
        source: text.into(),
        kind: Kind::Dialogue,
        file: "DoNotSend.rpa!game.rpyc".into(),
        line: 27466,
        speaker: Some(speaker.into()),
    }
}

fn scene(branch: usize, previous: Option<usize>) -> Scene {
    Scene {
        name: format!("secret_label_{branch}"),
        branch,
        previous,
    }
}

#[test]
fn older_tasks_keep_local_defaults_without_opting_into_external_references() {
    let upgraded: Options = serde_json::from_value(json!({"mode":"expert"})).unwrap();
    let data = serde_json::to_value(upgraded).unwrap();
    for key in ["compactContext", "semanticReview", "sharedUi"] {
        assert_eq!(data[key], true, "{key}");
    }
    assert_eq!(data["memorySource"], "");
    assert_eq!(data["references"], false);
}

#[test]
fn references_are_optional_data_for_matching_rows_only_and_never_truncated() {
    let rows = ["It is raining!", "Snow?", "Listen."].map(|s| line(s, "a"));
    let mut options: Options = serde_json::from_value(json!({
        "mode":"expert", "references":true, "memorySource":"private-project"
    }))
    .unwrap();
    let mut plan = Plan::new(
        &rows,
        &[Scene::default(), Scene::default(), Scene::default()],
        &options,
    )
    .unwrap();
    plan.set_references(HashMap::from([
        (0, ("It was raining!".into(), "下过雨！".into())),
        (1, ("Other branch.".into(), "其他分支。".into())),
        (2, ("Too long".into(), "长".repeat(2000))),
    ]));
    let context = |o: &Options| plan.context(&rows, &[2, 0], o, &HashMap::new());
    let c = context(&options);
    assert_eq!(
        c["references"],
        json!([{"id":1,"source":"It was raining!","target":"下过雨！"}])
    );
    assert!(!c.to_string().contains("private-project"));
    options.references = false;
    assert!(context(&options)["references"].is_null());
    options.references = true;
    for mode in ["fast", "quality"] {
        options.mode = mode.into();
        assert!(context(&options)["references"].is_null());
    }
}

#[test]
fn compact_labels_use_only_matched_terms_and_keep_expert_instructions() {
    let mut rows = [
        "Mina is my older sister.",
        "Mina promised to return.",
        "Mina is gone.",
        "archive",
        "The tide has turned.",
    ]
    .map(|s| line(s, "a"));
    let scenes: Vec<_> = (0..rows.len())
        .map(|i| scene(1, i.checked_sub(1)))
        .collect();
    let options = |compact| {
        serde_json::from_value::<Options>(json!({
            "mode":"expert", "compactContext":compact, "prompt":"统一用简体",
            "world":"故事发生在古代。", "terms":[
                {"source":"Mina", "target":"米娜", "note":"性格温和"},
                {"source":"archive", "target":"档案", "note":"存档菜单"}
            ]
        }))
        .unwrap()
    };
    for kind in [Kind::Interface, Kind::Character] {
        rows[3].kind = kind;
        rows[3].speaker = None;
        let context = |o: Options| {
            Plan::new(&rows, &scenes, &o)
                .unwrap()
                .context(&rows, &[3], &o, &HashMap::new())
        };
        let compact = context(options(true));
        let complete = context(options(false));
        assert_eq!(compact["terms"][0]["target"], "档案");
        assert_eq!(compact["prompt"], "统一用简体");
        assert_eq!(compact["routes"][0]["branch"], 1);
        for unrelated in ["米娜", "古代", "Mina", "tide"] {
            assert!(!compact.to_string().contains(unrelated), "{compact}");
            assert!(complete.to_string().contains(unrelated), "{complete}");
        }
    }
}

#[test]
fn compact_story_deduplicates_background_and_voice_but_keeps_actor_evidence() {
    let mut rows: Vec<_> = (0..15).map(|i| line(&format!("Line {i}"), "a")).collect();
    rows[0] = line("My sister Mina promised to return the key.", "a");
    rows[1] = line("Rain drifted over the frozen dunes.", "b");
    rows[1].kind = Kind::Narration;
    rows[12] = line("Mina, the key?", "a");
    let scenes: Vec<_> = (0..rows.len())
        .map(|i| scene(1, i.checked_sub(1)))
        .collect();
    let previous = HashMap::from([(8, "同一句旧台词".into())]);
    let context = |mode: &str, compact| {
        let o: Options = serde_json::from_value(json!({
            "mode":mode, "compactContext":compact, "world":"海滨小城。海滨小城。仍是冬季。"
        }))
        .unwrap();
        Plan::new(&rows, &scenes, &o)
            .unwrap()
            .context(&rows, &[12, 13], &o, &previous)
    };
    let quality = context("quality", true);
    let fast = context("fast", true);
    let full = context("expert", false);
    assert_eq!(quality["world"], "海滨小城。仍是冬季。");
    assert_eq!(
        quality.to_string().matches("同一句旧台词").count(),
        1,
        "{quality}"
    );
    assert_eq!(quality.to_string().matches("promised").count(), 1);
    assert!(!quality.to_string().contains("dunes"), "{quality}");
    assert!(full.to_string().contains("dunes"), "{full}");
    assert!(fast.to_string().len() < quality.to_string().len());
    assert!(quality.to_string().len() < full.to_string().len());
}

#[test]
fn repeated_speakers_keep_one_name_per_branch_without_rebilling_nearby_dialogue() {
    let mut entries: Vec<_> = (0..12).map(|i| line(&format!("Reply {i}"), "m")).collect();
    entries[0] = line("Mina", "m");
    entries[0].kind = Kind::Character;
    let mut scenes: Vec<_> = (0..12usize).map(|i| scene(1, i.checked_sub(1))).collect();
    scenes[8] = scene(2, None);
    for (i, s) in scenes.iter_mut().enumerate().skip(9) {
        s.branch = 2;
        s.previous = Some(i - 1);
    }
    let o = Options {
        mode: "quality".into(),
        ..Default::default()
    };
    let plan = Plan::new(&entries, &scenes, &o).unwrap();
    let ids: Vec<_> = (2..12).collect();
    let translated = HashMap::from([(0, "米娜".into()), (1, "紧邻上文".into())]);
    let c = plan.context(&entries, &ids, &o, &translated);
    let routes = c["routes"].as_array().unwrap();
    assert_eq!(routes.len(), ids.len());
    for branch in [1, 2] {
        assert_eq!(
            routes
                .iter()
                .filter(|r| r["branch"] == branch && r["name"] == "Mina")
                .count(),
            1,
            "{c}"
        );
    }
    assert_eq!(c.to_string().matches("紧邻上文").count(), 1, "{c}");
    assert_eq!(c["terms"][0]["target"], "米娜");
}

#[test]
fn one_mapping_carries_both_senses_but_never_crosses_routes_for_neighbors() {
    let lines = [
        line("A bank note.", "a"),
        line("Change?", "a"),
        line("Keep the coins!", "a"),
        line("Your dress is wet.", "b"),
        line("Change?", "b"),
        line("A dry coat.", "b"),
    ];
    let scenes = [
        scene(1, None),
        scene(1, Some(0)),
        scene(1, Some(1)),
        scene(2, None),
        scene(2, Some(3)),
        scene(2, Some(4)),
    ];
    let options = Options::default();
    let plan = Plan::new(&lines, &scenes, &options).unwrap();
    assert_eq!(plan.unique, [0, 1, 2, 3, 5]);
    assert_eq!(
        plan.batches
            .iter()
            .map(|b| b.ids.as_slice())
            .collect::<Vec<_>>(),
        [&[0, 1, 2][..], &[3, 4][..]]
    );
    assert!(plan.ambiguous(1));
    assert!(!plan.ambiguous(4));
    let previous = HashMap::from([(0, "钞票。".to_owned()), (3, "裙子湿了。".to_owned())]);
    let contexts = plan.context(&lines, &[1], &options, &previous);
    let senses = contexts["routes"].as_array().unwrap();
    assert_eq!(senses.len(), 2);
    for (row, want, unwanted) in [(&senses[0], "钞票", "裙子"), (&senses[1], "裙子", "钞票")]
    {
        assert_eq!(row["id"], 0);
        assert!(row.to_string().contains(want));
        assert!(!row.to_string().contains(unwanted));
    }
    let single = plan.context(&lines, &[4], &options, &previous).to_string();
    assert!(single.contains("裙子") && !single.contains("钞票"));
    for private in ["DoNotSend", "27466", "secret_label"] {
        assert!(!single.contains(private));
    }
}

#[test]
fn repeated_early_uses_cannot_push_a_late_branch_out_of_context() {
    let mut lines = Vec::new();
    let mut scenes = Vec::new();
    for i in 0..8 {
        lines.push(line(&format!("Coin {i}"), "a"));
        lines.push(line("Change?", "a"));
        scenes.push(scene(1, None));
        scenes.push(scene(1, Some(2 * i)));
    }
    lines.push(line("A wet dress", "b"));
    lines.push(line("Change?", "b"));
    scenes.push(scene(2, None));
    scenes.push(scene(2, Some(16)));
    let opt = Options::default();
    let plan = Plan::new(&lines, &scenes, &opt).unwrap();
    let data = plan.context(&lines, &[1], &opt, &HashMap::new());
    assert!(data.to_string().contains("A wet dress"), "{data}");
}

#[test]
fn identical_preceding_text_can_still_introduce_a_different_sense() {
    let lines = [
        "So ...",
        "Change?",
        "Keep the coins!",
        "So ...",
        "Change?",
        "A dry coat.",
    ]
    .map(|s| line(s, "a"));
    let scenes: Vec<_> = (0..lines.len())
        .map(|i| scene(1, i.checked_sub(1)))
        .collect();
    let opt = Options::default();
    let plan = Plan::new(&lines, &scenes, &opt).unwrap();
    assert!(plan.ambiguous(1));
    let data = plan.context(&lines, &[1], &opt, &HashMap::new());
    assert!(data.to_string().contains("Keep the coins!"));
    assert!(data.to_string().contains("A dry coat."));
}

#[test]
fn character_translation_follows_speaker_even_when_not_named_in_dialogue() {
    let mut name = line("葵", "a");
    name.kind = Kind::Character;
    let lines = [
        name,
        line("先輩、おかえり。", "a"),
        line("葵さんもどうぞ。", "b"),
    ];
    let scenes = [scene(1, None), scene(2, None), scene(2, Some(1))];
    let mut options = Options::default();
    let plan = Plan::new(&lines, &scenes, &options).unwrap();
    let previous = HashMap::from([(0, "小葵".to_owned())]);
    for id in [1, 2] {
        let data = plan.context(&lines, &[id], &options, &previous);
        assert_eq!(data["terms"][0]["target"], "小葵");
    }
    options.terms = vec![
        Term {
            source: "葵".into(),
            target: "阿葵".into(),
            note: "后辈，说话谦逊".into(),
            kind: "character".into(),
            alternatives: vec!["旧名".into()],
        },
        Term {
            source: "先輩".into(),
            target: "学长".into(),
            kind: "term".into(),
            ..Term::default()
        },
        Term {
            source: "London".into(),
            target: "伦敦".into(),
            ..Term::default()
        },
    ];
    options.world = "大正时代的列车".into();
    options.style = "自然口语".into();
    options.prompt = "保留前后辈称呼".into();
    let plan = Plan::new(&lines, &scenes, &options).unwrap();
    let data = plan.context(&lines, &[1], &options, &previous);
    assert_eq!(data["terms"].as_array().unwrap().len(), 2);
    for expected in [
        "学长",
        "阿葵",
        "后辈，说话谦逊",
        "大正时代",
        "自然口语",
        "保留前后辈称呼",
    ] {
        assert!(data.to_string().contains(expected), "{data}");
    }
    for irrelevant in ["旧名", "小葵", "伦敦"] {
        assert!(!data.to_string().contains(irrelevant));
    }
}

#[test]
fn review_flags_wrong_terms_without_substring_matches_or_speaker_false_positives() {
    let lines = [
        line("Anna", "a"),
        line("Annさん、先輩！", "b"),
        line("Anywhere.", "a"),
    ];
    let scenes = [scene(1, None), scene(1, Some(0)), scene(1, Some(1))];
    let options = Options {
        terms: [("Ann", "安"), ("先輩", "学长")]
            .map(|(s, t)| Term {
                source: s.into(),
                target: t.into(),
                ..Term::default()
            })
            .to_vec(),
        ..Options::default()
    };
    let plan = Plan::new(&lines, &scenes, &options).unwrap();
    assert!(!plan.conflict(0, "安娜"));
    assert!(!plan.conflict(0, "艾娜"));
    assert!(plan.conflict(1, "安小姐，前辈！"));
    assert!(!plan.conflict(1, "安小姐，学长！"));
    assert!(!plan.conflict(2, "随处。"));
}

#[test]
fn english_terms_stay_consistent_in_paraphrases_without_translating_variable_names() {
    let lines = [
        line("Welcome to Silver Moon Academy, [guest].", "a"),
        line("You made it to Silver Moon Academy!", "b"),
        line("Good morning, [guest].", "a"),
        line("Meet our guest.", "b"),
    ];
    let scenes: Vec<_> = (0..lines.len())
        .map(|i| scene(1, i.checked_sub(1)))
        .collect();
    let options = Options {
        terms: [("Silver Moon Academy", "银月学院"), ("guest", "客人")]
            .map(|(s, t)| Term {
                source: s.into(),
                target: t.into(),
                ..Term::default()
            })
            .to_vec(),
        ..Options::default()
    };
    let plan = Plan::new(&lines, &scenes, &options).unwrap();
    assert!(!plan.conflict(0, "欢迎来到银月学院，[guest]。"));
    assert!(plan.conflict(1, "你到月光学院啦！"));
    assert!(!plan.conflict(2, "早安，[guest]。"));
    assert!(plan.conflict(3, "来见见访客。"));
}

#[test]
fn rolling_summary_uses_only_translated_ancestors_and_stops_on_cycles() {
    let lines: Vec<_> = (0..40).map(|i| line(&format!("Line {i}"), "a")).collect();
    let mut scenes: Vec<_> = (0..40).map(|i: usize| scene(1, i.checked_sub(1))).collect();
    scenes[12].previous = Some(39);
    let options = Options::default();
    let plan = Plan::new(&lines, &scenes, &options).unwrap();
    let translated = (0..40).map(|i| (i, format!("已译第{i}行"))).collect();
    let data = plan.context(&lines, &[39], &options, &translated);
    let route = &data["routes"][0];
    assert!(route["summary"].to_string().contains("已译第"));
    assert!(route["before"].to_string().contains("已译第38行"));
    assert!(!route.to_string().contains("已译第39行"));
    assert!(!route.to_string().contains("已译第11行"));
}

#[test]
fn planner_respects_small_token_and_line_budgets_and_never_truncates_sources() {
    let lines: Vec<_> = (0..26)
        .map(|i| line(&format!("{} {i}", "日".repeat(100)), "a"))
        .collect();
    let scenes: Vec<_> = (0..26).map(|i: usize| scene(1, i.checked_sub(1))).collect();
    let mut options = Options::default();
    let ordinary = Plan::new(&lines, &scenes, &options).unwrap();
    assert!(ordinary.batches.iter().all(|b| b.ids.len() <= 24));
    options.budget = 512;
    let small = Plan::new(&lines, &scenes, &options).unwrap();
    assert!(small.batches.len() > ordinary.batches.len());
    assert_eq!(
        small
            .batches
            .iter()
            .flat_map(|b| b.ids.iter().copied())
            .collect::<Vec<_>>(),
        (0..26).collect::<Vec<_>>()
    );
    options.batch_size = 1;
    assert_eq!(
        Plan::new(&lines, &scenes, &options).unwrap().batches.len(),
        26
    );
    assert!(Plan::new(
        &[line(&"日".repeat(1000), "b")],
        &[scene(1, None)],
        &options
    )
    .is_err());
    let defaults = serde_json::to_value(Options::default()).unwrap();
    assert_eq!(defaults["mode"], json!("fast"));
    assert_eq!(defaults["batchSize"], 24);
}
