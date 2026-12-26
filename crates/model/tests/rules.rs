use droplingo_core::{Entry, Kind};
use droplingo_model::{
    rules::{diagnose, Rule, RuleSet},
    Term,
};

fn line(source: &str) -> Entry {
    Entry {
        source: source.into(),
        kind: Kind::Dialogue,
        speaker: Some("mei".into()),
        file: "game/script.rpy".into(),
        line: 1,
    }
}

fn rule(stage: &str, from: &str, to: &str) -> Rule {
    Rule {
        stage: stage.into(),
        from: from.into(),
        to: to.into(),
        enabled: true,
        ..Rule::default()
    }
}

#[test]
fn replacements_use_both_original_conditions_and_never_cascade() {
    let conditional = serde_json::from_value(serde_json::json!({
        "stage":"post", "from":"你", "to":"您", "enabled":true,
        "sourceContains":"sir", "speaker":"mei"
    }))
    .unwrap();
    let set = RuleSet::new(
        &[
            rule("pre", "sir", "captain"),
            rule("pre", "captain", "boss"),
            Rule {
                enabled: false,
                ..rule("pre", "Hi", "Hello")
            },
            conditional,
            rule("post", "您", "阁下"),
        ],
        &[],
    )
    .unwrap();
    let mut entry = line("Hi sir and captain.");
    assert_eq!(set.pre(&entry).unwrap(), "Hi captain and boss.");
    assert_eq!(entry.source, "Hi sir and captain.");
    assert_eq!(set.post(&entry, "你好，您早。").unwrap(), "您好，阁下早。");
    assert_eq!(set.post(&line("Hi."), "你好。").unwrap(), "你好。");
    entry.speaker = None;
    assert_eq!(set.post(&entry, "你好。").unwrap(), "你好。");
}

#[test]
fn reviewed_drafts_only_reapply_safe_cleanup_and_explicit_aliases() {
    let term = Term {
        source: "Ann".into(),
        target: "安娜".into(),
        alternatives: vec!["安妮".into()],
        ..Term::default()
    };
    let set = RuleSet::new(&[rule("post", "欢迎", "欢迎光临")], &[term]).unwrap();
    let entry = line("Welcome, Ann [guest]!");
    assert_eq!(
        set.post(&entry, "欢迎安娜[guest]。").unwrap(),
        "欢迎光临安娜[guest]。"
    );
    let revised = set.revision(&entry, "欢迎光临安妮 ！[guest]").unwrap();
    assert_eq!(revised, "欢迎光临安娜！[guest]");
    assert_eq!(set.revision(&entry, &revised).unwrap(), revised);
    assert!(set.revision(&entry, "欢迎光临安娜！").is_err());
}

#[test]
fn alias_needs_an_explicit_name_in_prose() {
    let term = Term {
        source: "Ann".into(),
        target: "安娜".into(),
        alternatives: vec!["安妮".into()],
        ..Term::default()
    };
    let set = RuleSet::new(&[], &[term]).unwrap();
    assert_eq!(set.post(&line("Hi, Ann."), "安妮好。").unwrap(), "安娜好。");
    assert_eq!(
        set.post(&line("Hi, Anna."), "安妮好。").unwrap(),
        "安妮好。"
    );
    assert_eq!(
        set.post(&line("Hi, [Ann]."), "安妮好，[Ann]。").unwrap(),
        "安妮好，[Ann]。"
    );
}

#[test]
fn dropped_negation_and_conditions_are_separate_findings() {
    let entry = line("If you lose the key, don't open the door.");
    let reasons = diagnose(&entry, "你弄丢了钥匙，打开门。");
    assert!(reasons.iter().any(|s| s.contains("否定")));
    assert!(reasons.iter().any(|s| s.contains("条件")));
    assert!(diagnose(&entry, "如果弄丢了钥匙，就别开门。").is_empty());
}

#[test]
fn longest_applicable_literal_wins_and_ties_keep_table_order() {
    let set = RuleSet::new(
        &[
            rule("pre", "Dr.", "short"),
            Rule {
                speaker: "other".into(),
                ..rule("pre", "Dr. Lee.", "unrelated")
            },
            rule("pre", "Dr. Lee", "doctor"),
            rule("pre", "Dr. Lee", "duplicate"),
            rule("pre", ".*", "star"),
        ],
        &[],
    )
    .unwrap();
    assert_eq!(
        set.pre(&line("Dr. Lee. Dr. .*")).unwrap(),
        "doctor. short star"
    );
}

#[test]
fn only_visible_text_is_edited_and_results_still_pass_structural_checks() {
    let set = RuleSet::new(
        &[
            rule("pre", "color", "hue"),
            rule("pre", "n", "N"),
            rule("post", "花", "朵"),
        ],
        &[],
    )
    .unwrap();
    let entry = line("{color=#f00}color n[/color[n]] 35 %(color)s \u{5c}n\n{#花}");
    assert_eq!(
        set.pre(&entry).unwrap(),
        "{color=#f00}hue N[/color[n]] 35 %(color)s \u{5c}n\n{#花}"
    );
    let draft = "{color=#f00}花[/color[n]] 35 %(color)s \u{5c}n\n{#花}";
    assert_eq!(
        set.post(&entry, draft).unwrap(),
        "{color=#f00}朵[/color[n]] 35 %(color)s \u{5c}n\n{#花}"
    );
    assert!(set.post(&entry, "丢了格式").is_err());
    let percent = RuleSet::new(&[rule("pre", "全", "s")], &[]).unwrap();
    assert!(percent.pre(&line("100%全新")).is_err());
}

#[test]
fn invalid_rules_are_rejected_up_front() {
    for bad in [
        rule("pre", "", "oops"),
        rule("post", "　", "空格"),
        rule("post", "某", ""),
        rule("pre", "strip", " "),
        rule("unknown", "a", "b"),
        rule("pre", "[item]", "item"),
        rule("post", "中", "{w}"),
        rule("pre", "x", "\n"),
        rule("post", "23", "1"),
        rule("post", "a", &"花".repeat(257)),
        Rule {
            source_contains: "a".repeat(129),
            ..rule("pre", "go", "run")
        },
        Rule {
            speaker: "a".repeat(129),
            ..rule("post", "a", "b")
        },
    ] {
        assert!(
            RuleSet::new(std::slice::from_ref(&bad), &[]).is_err(),
            "{bad:?}"
        );
    }
    assert!(RuleSet::new(&vec![rule("pre", "a", "b"); 501], &[]).is_err());
}

#[test]
fn punctuation_replacements_leave_decimals_signs_and_times_alone() {
    let rules = [
        rule("post", ".", "。"),
        rule("post", ",", "，"),
        rule("post", "-", "—"),
        rule("post", ":", "："),
    ];
    let set = RuleSet::new(&rules, &[]).unwrap();
    let entry = line("At 8:30 - balance: -1,234.50.");
    assert_eq!(
        set.post(&entry, "8:30 - 余额: -1,234.50.").unwrap(),
        "8:30 — 余额： -1,234.50。"
    );
}

#[test]
fn builtin_cleanup_retains_pauses_alignment_and_tags() {
    let set = RuleSet::new(&[], &[]).unwrap();
    let entry = line("\u{feff}Hello{#你 ，好}!");
    assert_eq!(set.pre(&entry).unwrap(), "Hello{#你 ，好}!");
    assert_eq!(
        set.post(&entry, "  你好 ，我  。等 ……{#你 ，好}！  ")
            .unwrap(),
        "  你好，我  。等 ……{#你 ，好}！  "
    );
}

#[test]
fn conflicting_aliases_and_existing_canonical_names_are_preserved() {
    let terms = [
        Term {
            source: "Ann".into(),
            target: "小安娜".into(),
            alternatives: vec!["安妮".into(), "安娜".into(), "凯特".into()],
            ..Term::default()
        },
        Term {
            source: "Kate".into(),
            target: "凯特".into(),
            alternatives: vec!["安妮".into()],
            ..Term::default()
        },
    ];
    let set = RuleSet::new(&[], &terms).unwrap();
    for draft in ["安妮来了。", "凯特来了。", "小安娜来了。", "安娜和安娜。"]
    {
        assert_eq!(set.post(&line("Here is Ann."), draft).unwrap(), draft);
    }
    assert_eq!(
        set.post(&line("Here is Ann."), "安娜来了。").unwrap(),
        "小安娜来了。"
    );
    let set = RuleSet::new(&[rule("post", "女孩", "安娜")], &terms).unwrap();
    assert_eq!(
        set.post(&line("Here is Ann."), "女孩来了。").unwrap(),
        "安娜来了。"
    );
}

#[test]
fn diagnostic_checks_only_visible_prose_and_avoids_proper_names() {
    for (source, target) in [
        ("OK", "OK"),
        (
            "Welcome to Silver Moon Academy!",
            "欢迎来到 Silver Moon Academy！",
        ),
        ("Hi, [not_if]!", "嗨，[not_if]！"),
        (
            "Wait {#If you don't want it}",
            "等等{#If you don't want it}",
        ),
        ("A gift for you.", "给你的礼物。"),
        ("鍵がなければ入れません。", "如果没有钥匙，就进不去。"),
    ] {
        assert_eq!(
            diagnose(&line(source), target),
            Vec::<String>::new(),
            "{target}"
        );
    }
    let name = Entry {
        kind: Kind::Character,
        ..line("The Scarlet Queen")
    };
    assert!(diagnose(&name, "The Scarlet Queen").is_empty());
}

#[test]
fn residual_language_repetition_and_extreme_lengths_have_readable_reasons() {
    for (source, target, issue) in [
        ("Please open the gate.", "请 open the gate。", "原文"),
        ("もう行かないで。", "もう行かないで。", "原文"),
        ("鍵がなければ入れません。", "有钥匙，可以进去。", "否定"),
        ("鍵がなければ入れません。", "有钥匙，可以进去。", "条件"),
        ("Let me go now.", "让我走让我走让我走！", "重复"),
        (
            "This train stops only at the station on the other side of the river.",
            "火车。",
            "长度",
        ),
        (
            "Wait here.",
            "很久以前有一位少女在日落之前独自穿过森林和山谷，经过漫长旅程才终于到达远方港口。",
            "长度",
        ),
    ] {
        let reasons = diagnose(&line(source), target);
        assert!(
            reasons.iter().any(|s| s.contains(issue)),
            "{issue} missing for {target} in {reasons:?}"
        );
    }
}

#[test]
fn mixed_dialogue_report() {
    let rules = [
        Rule {
            source_contains: "gate".into(),
            ..rule("pre", "keycard", "access card")
        },
        Rule {
            speaker: "mei".into(),
            source_contains: "shop".into(),
            ..rule("post", "老板", "店长")
        },
        rule("pre", "きっぷ", "切符"),
    ];
    let terms = [
        Term {
            source: "Hana".into(),
            target: "花奈".into(),
            alternatives: vec!["花娜".into(), "小花".into()],
            ..Term::default()
        },
        Term {
            source: "花子".into(),
            target: "花子".into(),
            alternatives: vec!["小花".into()],
            ..Term::default()
        },
    ];
    let set = RuleSet::new(&rules, &terms).unwrap();

    // Self-written dialogue. None in a replacement column means leave it
    // unchanged. Labels describe the human reading, including implied meaning
    // that a keyword detector may miss. Score diagnostics once per sentence.
    #[rustfmt::skip]
    let cases = [
        // source, draft, desired pre, desired post, actual issue
        ("Use the keycard at the gate.", "在闸门刷卡。", Some("Use the access card at the gate."), None, ""),
        ("Hana left the keycard at the gate.", "花娜把卡落在闸门了。", Some("Hana left the access card at the gate."), Some("花奈把卡落在闸门了。"), ""),
        ("Ask the shop owner.", "问问老板。", None, Some("问问店长。"), ""),
        ("きっぷは{b}ここ{/b}で。", "请在{b}这里{/b}购票。", Some("切符は{b}ここ{/b}で。"), None, ""),
        ("Hana has [n] tickets.", "花娜有[n]张票。", None, Some("花奈有[n]张票。"), ""),
        ("もう帰ろう。", "我们回去吧 。", None, Some("我们回去吧。"), ""),
        ("If the shop is open, ask the owner.", "店铺开着，去问老板。", None, Some("店铺开着，去问店长。"), "条件"),
        ("きっぷをなくさないで。", "把票弄丢。", Some("切符をなくさないで。"), None, "否定"),
        ("Hide the keycard.", "藏好门卡。", None, None, ""),
        ("Gate ID [keycard] at the gate.", "闸机编号[keycard]。", None, None, ""),
        ("I work for the boss.", "我给老板打工。", None, None, ""),
        ("Has Hanae left yet?", "花娜绘走了吗？", None, None, ""),
        ("Hana is on the next train.", "小花坐下一班车。", None, None, ""),
        ("花子を見た？", "见到小花了吗？", None, None, ""),
        ("[Hana] arrived!", "花娜到了，[Hana]！", None, None, ""),
        ("Show{#きっぷ}", "出示{#きっぷ}", None, None, ""),
        ("Take the Blue Star Express.", "请搭乘 Blue Star Express。", None, None, ""),
        ("もし雨なら、ここで待って。", "要是下雨，在这里等。", None, None, ""),
        ("Tickets cost 12.50 each.", "每张票12.50元。", None, None, ""),
        ("Don't touch the red lever.", "拉一下红色拉杆。", None, None, "否定"),
        ("遅れたら連絡して。", "你迟到了，联系我。", None, None, "条件"),
        ("Stay behind the yellow line.", "请站在 the yellow line 后。", None, None, "残留"),
        ("お待たせしました。", "お待たせしました。", None, None, "残留"),
        ("The train is here.", "车来了，车来了，车来了。", None, None, "重复"),
        ("Keep walking past the square until you see the station clock.", "走。", None, None, "长度"),
        ("心配しないで。", "放心吧。", None, None, ""),
        ("The pass is valid.", "通行证无效。", None, None, "否定"),
        ("Please arrive no later than sunset.", "请最迟在日落时抵达。", None, None, ""),
    ];
    let (mut changed, mut hits, mut unwanted) = (0, 0, 0);
    let (mut issues, mut detected, mut false_alarms) = (0, 0, 0);
    let mut wrong = Vec::new();
    for (src, draft, pre, post, label) in cases {
        let entry = line(src);
        let before = set.pre(&entry).unwrap();
        let after = set.post(&entry, draft).unwrap();
        let expected = pre.is_some() || post.is_some();
        changed += usize::from(expected);
        if before == pre.unwrap_or(src) && after == post.unwrap_or(draft) {
            hits += usize::from(expected);
        } else {
            unwanted += usize::from(!expected);
            wrong.push(src);
        }
        let warnings = diagnose(&entry, &after);
        if label.is_empty() {
            if !warnings.is_empty() {
                false_alarms += 1;
                eprintln!("误报 {src} → {after} {warnings:?}");
            }
        } else {
            issues += 1;
            if warnings.iter().any(|w| w.contains(label)) {
                detected += 1;
            } else {
                eprintln!("漏报 {label} {src} → {after}");
            }
        }
    }
    let total = cases.len();
    eprintln!("{total} 句，替换命中 {hits}/{changed}，误替换 {unwanted}/{}，诊断命中 {detected}/{issues}，误报 {false_alarms}/{}", total-changed, total-issues);
    assert!(wrong.is_empty(), "wrong pre/post results: {wrong:?}");
    assert_eq!((detected, false_alarms), (9, 0));
}

#[test]
fn affirmative_statements_bounds_and_explicit_referents_are_diagnostic_only() {
    let set = RuleSet::new(&[], &[]).unwrap();
    for (source, draft, issue) in [
        ("Your permit is valid.", "你的许可证无效。", "否定"),
        ("この券は有効です。", "这张票已经失效了。", "否定"),
        ("The captain is alive.", "队长已经死了。", "否定"),
        ("弟はまだ生きている。", "弟弟已经去世了。", "否定"),
        ("Bring at least 5 coins.", "最多带5枚硬币。", "数量"),
        ("No more than 6 entries.", "最少6个名额。", "数量"),
        ("3人以上で来てください。", "最多3个人来。", "数量"),
        ("定員は8名以下です。", "人数至少8人。", "数量"),
        ("He was asleep.", "她睡着了。", "代词"),
        ("彼女はもう帰った。", "他已经回去了。", "代词"),
        ("Jo is my older sister.", "乔是我妹妹。", "亲属"),
        ("ユウは私の弟だ。", "小优是我哥哥。", "亲属"),
    ] {
        let entry = line(source);
        assert_eq!(set.post(&entry, draft).unwrap(), draft);
        let issues = diagnose(&entry, draft);
        assert!(
            issues.iter().any(|s| s.contains(issue)),
            "{source} → {draft} {issues:?}"
        );
    }
}

#[test]
fn independent_meaning_controls_avoid_ambiguous_subjects_and_implicit_negation() {
    for (source, target) in [
        ("The voucher is valid until Friday.", "券到周五才失效。"),
        ("It isn't valid.", "这就无效了。"),
        ("The pass is valid.", "通行证还没失效。"),
        ("No more than 3 guests.", "最多3名客人。"),
        ("No fewer than 4 boats.", "至少4条船。"),
        ("No more than 2 guests. Don't leave.", "最多2名客人。别走。"),
        ("At least 2, at most 6.", "至少2个，最多6个。"),
        ("3回しか残っていない。", "只剩3次了。"),
        ("人数は5名以下。", "最多5人。"),
        ("君も一緒に来ませんか。", "你也一起来吧。"),
        ("彼女は彼を待っていた。", "他正是她等的那个人。"),
        ("彼は彼女の同僚だよ。", "她的同事就是他。"),
        ("She has a guitar.", "她有一把吉他。"),
        ("He asked her to leave.", "她被请出去了。"),
        ("She has left.", "已经走了。"),
        ("They took the last seat.", "他坐了最后一个座位。"),
        ("帰ったよ。", "她回去了。"),
        ("お姉さんと弟さん。", "姐姐和弟弟。"),
        (
            "My older sister called my younger brother.",
            "我弟弟接到了姐姐的电话。",
        ),
        ("The [he] in {#she} comes first.", "[he] 在{#she}里排第一。"),
    ] {
        let issues = diagnose(&line(source), target);
        assert!(issues.is_empty(), "{source} → {target} {issues:?}");
    }
    assert!(diagnose(
        &line("No more than 2 guests. Don't leave."),
        "最多2名客人。离开吧。"
    )
    .iter()
    .any(|s| s.contains("否定")));
}

#[test]
fn implicit_restrictions_keep_their_meaning_without_a_chinese_negative() {
    for (source, target) in [
        ("Sure. If you're a spider.", "当然。前提你是只蜘蛛。"),
        (
            "どっちか片方しか、選べないんだよね。",
            "只能选其中一边，对吧。",
        ),
        ("一枚しか買えません。", "只可以买一张。"),
        (
            "Please arrive no later than sunset.",
            "请最迟在日落时抵达。",
        ),
        ("心配しないで。", "放心吧。"),
    ] {
        assert!(
            diagnose(&line(source), target).is_empty(),
            "{source} → {target}"
        );
    }
    for (source, target, hint) in [
        ("If you leave, take it.", "出门的时候，带上它。", "条件"),
        ("どっちか片方しか選べない。", "两个都能选。", "否定"),
        ("しかし選べない。", "只能选。", "否定"),
        ("一つしか買えない。使えない。", "只能买一个。能用。", "否定"),
        (
            "No later than noon. Don't come alone.",
            "最迟中午。独自来。",
            "否定",
        ),
        (
            "心配しないで。ここには来ないで。",
            "放心吧。到这儿来。",
            "否定",
        ),
    ] {
        assert!(
            diagnose(&line(source), target)
                .iter()
                .any(|s| s.contains(hint)),
            "{source} → {target}"
        );
    }
}
