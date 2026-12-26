use droplingo_core::{Entry, Kind, Scene};
use droplingo_model::prompts::{translation, Variant};
use droplingo_model::rules::{diagnose, RuleSet};
use droplingo_model::{Options, Plan};
use serde_json::json;

fn line(text: &str) -> Entry {
    Entry {
        source: text.into(),
        kind: Kind::Dialogue,
        speaker: Some("a".into()),
        file: "private.rpy".into(),
        line: 1,
    }
}

fn check(cases: &[(&str, &str, &str)]) {
    let set = RuleSet::new(&[], &[]).unwrap();
    let mut missed = Vec::new();
    for &(src, draft, expected) in cases {
        let entry = line(src);
        assert_eq!(set.revision(&entry, draft).unwrap(), draft);
        let issues = diagnose(&entry, draft);
        if !issues.iter().any(|reason| reason.contains(expected)) {
            missed.push((src, draft, expected, issues));
        }
    }
    assert!(missed.is_empty(), "{missed:#?}");
}

#[test]
fn mismatched_experiencer_agent_and_object_trigger_review_without_changing_text() {
    check(&[
        (
            "僕が君にがっかりしないことは、君が知ってのとおりだよ。",
            "你也知道，我不会让你失望。",
            "主客体",
        ),
        ("私はあなたに失望した。", "我让你失望了。", "主客体"),
        (
            "I won't be disappointed in you.",
            "我不会让你失望。",
            "主客体",
        ),
        ("I won't disappoint you.", "我不会对你失望。", "主客体"),
        ("She saved him.", "他救了她。", "主客体"),
        ("彼が彼女を助けた。", "她救了他。", "主客体"),
        ("I gave you a key.", "你给了我一把钥匙。", "主客体"),
        ("僕は君に鍵を渡した。", "你把钥匙交给了我。", "主客体"),
        (
            "私はあなたから手紙をもらった。",
            "我给了你一封信。",
            "主客体",
        ),
        ("I saw her.", "我见到他了。", "指代"),
        ("僕は彼を見た。", "我看见了她。", "指代"),
    ]);
}

#[test]
fn weak_conditions_and_reversed_negatives_are_separate_from_missing_markers() {
    check(&[
        (
            "You may enter only if the bell rings.",
            "只要钟响就能进去。",
            "必要条件",
        ),
        ("Unless it rains, we'll go.", "如果下雨，我们就走。", "条件"),
        (
            "鍵がない限り、入れない。",
            "只要有钥匙，就可以进去。",
            "必要条件",
        ),
        ("The door is still locked.", "门已经打开了。", "否定"),
        ("明かりはまだ消えていない。", "灯还没亮。", "否定"),
        ("I may not be able to return.", "我可能会回来。", "否定"),
        ("行けないかもしれない。", "也许能去。", "否定"),
    ]);
}

#[test]
fn distinctive_sounds_and_unjustified_additions_are_detected_even_at_normal_length() {
    check(&[
        (
            "The radio crackled before I could answer.",
            "我还没来得及回答，无线电就响了。",
            "声音",
        ),
        ("An old radio crackled.", "旧收音机响了。", "声音"),
        ("ラジオからザーザーと音がした。", "收音机响了。", "声音"),
        ("He nodded.", "他点点头，转身离开了。", "增译"),
        ("彼女は笑った。", "她笑了，推开门走了出去。", "增译"),
        ("私の名前が書いてある。", "这是我亲手写上去的名字。", "增译"),
        ("Mina smiled.", "米娜笑了，转身就走。", "增译"),
        ("律は頷いた。", "律点了点头，离开了。", "增译"),
    ]);
}

#[test]
fn implicit_negatives_causatives_passives_and_ambiguous_pronouns_remain_unflagged() {
    let cases = [
        (
            "僕が君にがっかりしないことは、君が知ってのとおりだよ。",
            "你也知道，我不会对你失望。",
        ),
        ("僕は君をがっかりさせた。", "我让你失望了。"),
        ("I won't let you down.", "我不会让你失望。"),
        ("She saved him.", "他是被她救的。"),
        ("彼が彼女を助けた。", "她得到了他的帮助。"),
        ("I saw her brother.", "我见到了她哥哥。"),
        ("I gave you a key.", "你收到的是我给你的钥匙。"),
        ("I gave you a key.", "我给了你一把钥匙。"),
        ("僕は君に鍵を渡した。", "我把钥匙给了你。"),
        ("私はあなたから手紙をもらった。", "我收到了你给我的信。"),
        ("Mina smiled and left.", "米娜笑了，转身就走。"),
        ("Mina smiled.", "米娜微微一笑。"),
        ("律は頷いた。", "律点点头。"),
        ("I told him about her.", "我告诉他了。"),
        ("I saw [her].", "我看见了[her]。"),
        ("Only if it rains.", "非得下雨才行。"),
        ("Unless it rains, we'll go.", "要是不下雨，我们就走。"),
        ("鍵がない限り、入れない。", "除非有钥匙，否则进不去。"),
        ("行かなければならない。", "必须去。"),
        ("行かないといけない。", "得去。"),
        ("もう帰ったかもしれない。", "也许已经走了。"),
        ("さよなら。", "再见。"),
        (
            "The radio crackled before I could answer.",
            "我还没回答，电台就传来一阵杂音。",
        ),
        ("The radio crackled.", "无线电滋啦作响。"),
        ("ラジオからザーザーと音がした。", "收音机传来沙沙声。"),
        ("雨がザーザー降っていた。", "大雨倾盆而下。"),
        ("The radio crackled.", "无线电里传来一阵电波干扰声。"),
        (
            "It is only if you need time that I will stay.",
            "你需要时间的话我才会留下。",
        ),
        ("He nodded, turned and left.", "他点头，转身离开了。"),
        ("彼女は笑ってから出ていった。", "她笑了，随后走了出去。"),
        ("私の名前が書いてある。", "上面写着我的名字。"),
        ("The radio [crackled].", "收音机[crackled]响了。"),
    ];
    let mut alarms = Vec::new();
    for (src, target) in cases {
        let warnings = diagnose(&line(src), target);
        if !warnings.is_empty() {
            alarms.push((src, target, warnings));
        }
    }
    assert!(alarms.is_empty(), "{alarms:#?}");
}

#[test]
fn semantic_guidance_is_stable_across_translation_and_review_and_keeps_user_data_out() {
    let rows = [line("She left."), line("私が帰った。")];
    let context =
        json!({"mode":"quality", "references":[{"id":1,"source":"private","target":"旧句"}]});
    let guidance = translation(Variant::D, &rows, &context, true);
    assert_eq!(
        guidance,
        translation(Variant::D, &rows, &json!({"mode":"quality"}), false)
    );
    for check in [
        "主客体",
        "指代",
        "否定",
        "必要条件",
        "声音",
        "增译",
        "跨章",
        "references",
    ] {
        assert!(guidance.contains(check), "missing {check} in {guidance}");
    }
    assert!(!guidance.contains("private") && !guidance.contains("旧句"));
}

#[test]
fn mode_gates_semantics_without_disabling_base_warnings() {
    let entry = line("The radio crackled.");
    for (mode, toggle, expected) in [
        ("fast", true, false),
        ("quality", true, true),
        ("expert", true, true),
        ("expert", false, false),
    ] {
        let opt = Options {
            mode: mode.into(),
            semantic_review: toggle,
            ..Default::default()
        };
        let plan = Plan::new(std::slice::from_ref(&entry), &[Scene::default()], &opt).unwrap();
        assert_eq!(
            plan.diagnose(0, &entry, "收音机响了。")
                .iter()
                .any(|s| s.contains("声音")),
            expected,
            "{mode}"
        );
        assert!(plan
            .diagnose(0, &entry, "The radio crackled.")
            .iter()
            .any(|s| s.contains("残留")));
    }
}

#[test]
fn conflicting_family_callbacks_follow_only_unambiguous_ancestors() {
    for (fact, source, wrong, correct) in [
        (
            "Mina is my older sister.",
            "Mina came home again.",
            "妹妹米娜又回来了。",
            "姐姐米娜又回来了。",
        ),
        (
            "律は私の弟だ。",
            "律がまた帰ってきた。",
            "哥哥律又回来了。",
            "弟弟律又回来了。",
        ),
    ] {
        let mut rows: Vec<_> = (0..82).map(|i| line(&format!("Pause {i}."))).collect();
        rows[0] = line(fact);
        rows[81] = line(source);
        let mut scenes: Vec<_> = (0..rows.len())
            .map(|i| Scene {
                name: format!("chapter{}", i / 40),
                previous: i.checked_sub(1),
                branch: 1,
            })
            .collect();
        let opt = Options {
            mode: "quality".into(),
            ..Default::default()
        };
        let check = |scenes: &[Scene], draft: &str| {
            let plan = Plan::new(&rows, scenes, &opt).unwrap();
            plan.diagnose(81, &rows[81], draft)
        };
        assert!(
            check(&scenes, wrong).iter().any(|s| s.contains("前文")),
            "{source}"
        );
        assert!(check(&scenes, correct).is_empty(), "{source}");
        scenes[40].previous = None;
        assert!(check(&scenes, wrong).is_empty(), "{source}");
    }
}

#[test]
fn uncertainty_and_order_are_reviewed_only_when_explicitly_reversed() {
    check(&[
        ("Maybe he was right.", "他肯定是对的。", "推测"),
        ("I might be late.", "我一定会迟到。", "推测"),
        ("明日は雨かもしれない。", "明天肯定下雨。", "推测"),
        ("Before sunrise, we left.", "日出后，我们动身了。", "先后"),
        ("After sunset, go home.", "日落前回家。", "先后"),
        ("夜明け前に帰った。", "天亮后回去了。", "先后"),
    ]);
    for (source, target) in [
        ("Maybe he was right.", "他也许是对的。"),
        ("Maybe he was right.", "他说得不一定对。"),
        ("Perhaps she might come.", "也许她一定要来。"),
        ("Before sunrise, we left.", "日出前，我们出发后就没停。"),
        ("After sunset, go home.", "日落后赶在天黑前回家。"),
        ("明日は雨かもしれない。", "明天不一定会下雨。"),
        ("You might have to leave.", "你可能一定得走。"),
    ] {
        assert!(
            !diagnose(&line(source), target)
                .iter()
                .any(|x| x.contains("推测") || x.contains("先后")),
            "{source}"
        );
    }
}
