//! High-precision review hints for visible prose. Require explicit evidence
//! on both sides. Never infer gender, translate text, or rewrite a draft here.
use super::diagnostics::has;

pub(super) fn inspect(src: &str, dst: &str, issues: &mut Vec<String>) {
    let dst = dst.trim().trim_end_matches(['。', '！', '.', '!']);
    // A tentative claim becoming a certainty can spoil a reveal. Require
    // explicit certainty, not just the absence of a literal "maybe".
    if ([
        "maybe ",
        "perhaps ",
        "i might ",
        "it might ",
        "she might ",
        "he might ",
    ]
    .iter()
    .any(|s| src.starts_with(s))
        || src.ends_with("かもしれない")
        || src.ends_with("かもしれません"))
        && has(dst, &["肯定", "一定", "绝对", "毫无疑问"])
        && !has(
            dst,
            &[
                "不一定",
                "未必",
                "也许",
                "可能",
                "说不定",
                "或许",
                "大概",
                "不肯定",
                "不绝对",
                "没准",
                "恐怕",
                "不敢肯定",
            ],
        )
        && !src.contains([',', '，', '?', '？'])
    {
        issues.push("推测可能被译为肯定，请核实原文的确定程度".into());
    }
    for (en, ja, names) in [
        ("sunrise", "夜明け", &["日出", "天亮", "破晓"]),
        ("sunset", "日没", &["日落", "日暮", "落日"]),
    ] {
        for (prep, when, opposite) in [("before", "前", "后"), ("after", "后", "前")] {
            if (src.starts_with(&format!("{prep} {en},"))
                || src.starts_with(&format!("{ja}{when}に")))
                && names
                    .iter()
                    .any(|name| dst.starts_with(&format!("{name}{opposite}")))
            {
                issues.push("事件先后可能颠倒，请核实时间关系".into());
            }
        }
    }
    if changed_experiencer(src, dst) {
        issues.push("主客体可能颠倒，请核实谁对谁失望、是否为使役".into());
    } else if reversed_transfer(src, dst) {
        issues.push("主客体可能颠倒，请核实谁把物品交给谁".into());
    } else if let Some((subject, object, verbs)) = transitive(src) {
        let dst = dst.trim_end_matches('了');
        if has(dst, verbs) && !dst.contains(['被', '让', '给', '由', '把', '为', '，', '、'])
        {
            if dst.starts_with(object) && dst.ends_with(subject) {
                issues.push("主客体可能颠倒，请核对施事和受事".into());
            } else if dst.starts_with(subject)
                && !dst.contains(object)
                && matches!(
                    (object, dst.chars().last()),
                    ('他', Some('她')) | ('她', Some('他'))
                )
            {
                issues.push("宾语代词的指代可能有误".into());
            }
        }
    }
    if weaker_condition(src, dst) {
        issues.push("必要条件或例外条件可能改成了充分条件".into());
    }
    if reversed_state(src, dst) {
        issues.push("否定或状态可能反转，请核对事物当前状态".into());
    }
    if lost_sound(src, dst) {
        issues.push("可能遗漏了声音的具体特征，请核对拟声和杂音".into());
    }
    if invented_action(src, dst) {
        issues.push("可能增译了动作或执行者，请确认原文有依据".into());
    }
}

fn reversed_transfer(src: &str, dst: &str) -> bool {
    if !dst.contains('给') || dst.contains(['被', '让', '，', '。', '、']) {
        return false;
    }
    let first = ["僕は", "私は", "俺は", "僕が", "私が", "俺が"]
        .iter()
        .any(|s| src.starts_with(s));
    let gave = src.starts_with("i gave you ")
        || src.starts_with("i handed you ")
        || first
            && has(src, &["君に", "あなたに"])
            && (src.ends_with("を渡した") || src.ends_with("をあげた"));
    let received = src.starts_with("you gave me ")
        || src.starts_with("you handed me ")
        || first
            && has(src, &["君から", "あなたから"])
            && (src.ends_with("をもらった") || src.ends_with("を受け取った"));
    let (giver, recipient) = if gave {
        ('你', '我')
    } else if received {
        ('我', '你')
    } else {
        return false;
    };
    dst.strip_prefix(giver)
        .and_then(|rest| rest.split_once('给'))
        .is_some_and(|(before, after)| {
            !before.contains(recipient) && after.trim_start_matches('了').starts_with(recipient)
        })
}

// 「君にがっかりする」 describes the speaker's reaction. 「君をがっかり
// させる」 has the reverse direction. Match an explicit pair of participants.
fn changed_experiencer(src: &str, dst: &str) -> bool {
    if !dst.contains("失望") || !dst.contains('我') {
        return false;
    }
    let experiencer = has(src, &["disappointed in you", "disappointed with you"])
        && src.starts_with("i ")
        || has(src, &["僕が", "僕は", "私は", "私が", "俺が", "俺は"])
            && has(
                src,
                &[
                    "君にがっかり",
                    "あなたにがっかり",
                    "君に失望",
                    "あなたに失望",
                ],
            )
            && !src.contains("させ");
    let causes = src.starts_with("i ") && has(src, &["disappoint you", "let you down"])
        || has(src, &["僕が", "僕は", "私は", "私が", "俺が", "俺は"])
            && has(
                src,
                &[
                    "君をがっかりさせ",
                    "あなたをがっかりさせ",
                    "君を失望させ",
                    "あなたを失望させ",
                ],
            );
    experiencer && has(dst, &["让你失望", "使你失望", "令你失望", "让您失望"])
        || causes && has(dst, &["对你失望", "对你感到失望", "对您失望"])
}

// Match only simple, active, single-verb clauses with two explicit pronouns.
// In particular, "her" followed by a noun may be possessive.
fn transitive(src: &str) -> Option<(char, char, &'static [&'static str])> {
    let pronoun = |s| match s {
        "i" | "me" | "僕" | "私" | "俺" => Some('我'),
        "you" | "君" | "あなた" => Some('你'),
        "he" | "him" | "彼" => Some('他'),
        "she" | "her" | "彼女" => Some('她'),
        _ => None,
    };
    let (subject, verb, object) = if src.is_ascii() {
        let mut words = src.split_whitespace();
        let triple = (words.next()?, words.next()?, words.next()?);
        if words.next().is_some() {
            return None;
        }
        triple
    } else {
        let (subject, rest) = src.split_once(['は', 'が'])?;
        let (object, verb) = rest.split_once('を')?;
        (subject, verb, object)
    };
    let verbs: &[&str] = match verb {
        "save" | "saved" | "saves" | "助けた" | "救った" => &["救", "帮助"],
        "saw" | "see" | "sees" | "見た" | "見かけた" => &["见", "看到"],
        "helped" | "help" | "helps" | "手伝った" => &["帮"],
        "love" | "loves" | "loved" | "愛している" => &["爱"],
        "trust" | "trusts" | "trusted" | "信じた" => &["信"],
        "hit" | "hits" | "struck" | "殴った" => &["打", "揍"],
        "killed" | "殺した" => &["杀"],
        _ => return None,
    };
    Some((pronoun(subject)?, pronoun(object)?, verbs))
}

fn weaker_condition(src: &str, dst: &str) -> bool {
    let necessary = has(
        src,
        &[
            "only if ",
            "only when ",
            "only after ",
            "ない限り",
            "場合に限り",
        ],
    );
    let exception = src.split_whitespace().any(|s| s == "unless");
    if !(necessary || exception) || has(dst, &["只有", "才", "除非", "否则", "不然", "前提"])
    {
        return false;
    }
    if exception
        && (dst.contains(['没', '不', '未', '无', '别']) || has(src, &["not ", "n't ", "n’t "]))
    {
        return false;
    }
    dst.contains("只要") || dst.contains('就') && has(dst, &["如果", "假如", "要是", "若"])
}

fn reversed_state(src: &str, dst: &str) -> bool {
    (src.ends_with(" is still locked") || src.ends_with("はまだ施錠されている"))
        && has(dst, &["已打开", "已经打开", "已经开了", "已经解锁"])
        && !dst.contains(['没', '不', '未'])
        || (src.ends_with(" hasn't gone out") || src.ends_with("はまだ消えていない"))
            && has(src, &["light", "lamp", "明かり", "ランプ", "電気"])
            && has(dst, &["还没亮", "尚未亮", "没点亮", "未点亮", "没开灯"])
}

fn lost_sound(src: &str, dst: &str) -> bool {
    let radio = has(
        src,
        &[
            "radio crackled",
            "radio crackles",
            "static crackled",
            "intercom crackled",
        ],
    ) || has(src, &["ラジオ", "無線", "スピーカー"])
        && has(src, &["ザーザー", "ザザー", "ジジッ"]);
    radio
        && !has(
            dst,
            &[
                "杂音", "电流", "噪", "静电", "爆裂", "嘈杂", "嘶", "沙", "滋", "嗞", "吱", "刺啦",
                "噼", "噗", "咔", "劈啪", "哗", "嚓", "干扰", "嘁", "哔", "刺耳",
            ],
        )
}

fn invented_action(src: &str, dst: &str) -> bool {
    let single = src
        .split_once([' ', 'は', 'が'])
        .is_some_and(|(name, action)| {
            !name.is_empty()
                && name.chars().all(char::is_alphabetic)
                && matches!(
                    action,
                    "nodded"
                        | "smiled"
                        | "laughed"
                        | "shrugged"
                        | "frowned"
                        | "笑った"
                        | "微笑んだ"
                        | "頷いた"
                        | "うなずいた"
                )
        });
    single
        && has(
            dst,
            &["转身", "离开", "走出", "推开", "关上", "跑开", "走了出去"],
        )
        || src.contains("私の名前が書いてある")
            && !has(src, &["私が", "自分で", "自筆"])
            && has(dst, &["我亲手", "我写的", "我写下", "我自己写"])
}
