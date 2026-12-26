use super::prose;
use droplingo_core::{Entry, Kind};

/// Soft warnings only. Structural errors are reported by the core validator.
pub fn diagnose(entry: &Entry, target: &str) -> Vec<String> {
    diagnose_with(entry, target, true)
}

pub(crate) fn diagnose_with(entry: &Entry, target: &str, semantic: bool) -> Vec<String> {
    let mut reasons = Vec::new();
    if entry.kind == Kind::Character {
        return reasons;
    }
    let (Ok(source), Ok(target)) = (prose(&entry.source), prose(target)) else {
        return reasons;
    };
    let letters = |s: &str| s.chars().filter(|c| c.is_alphabetic()).count();
    let (src, dst) = (letters(&source), letters(&target));
    if src == 0 {
        return reasons;
    }
    if foreign(&target) {
        reasons.push("译文疑似残留英日原文".into());
    }
    if dst >= 6 && repeated(&target) && !repeated(&source) {
        reasons.push("译文有连续重复的字词".into());
    }
    if src >= 20 && dst * 8 < src || dst >= 32 && dst > src * 3 {
        reasons.push("译文长度与原文相差过大".into());
    }
    if src >= 4 && target.contains(|c| matches!(c, '\u{3400}'..='\u{9fff}')) {
        let source = source.to_ascii_lowercase();
        let (negative, conditional) = cues(&source);
        if negative
            && !target.contains(|c| "不没别勿无非未莫禁甭免休拒".contains(c))
            && !implicit_negative(&source, &target)
        {
            reasons.push("原文的否定含义可能遗漏".into());
        }
        let statement = source.trim().trim_end_matches(['.', '。', '!', '！']);
        if semantic && matches!(entry.kind, Kind::Dialogue | Kind::Narration | Kind::Choice) {
            super::semantics::inspect(statement, &target, &mut reasons);
        }
        if !negative && !conditional {
            if reversed_statement(statement, &target) {
                reasons.push("原文肯定，译文可能改成了否定".into());
            }
            if changed_relative(statement, &target) {
                reasons.push("亲属称谓的长幼或身份可能有误".into());
            }
        }
        if reversed_bound(&source, &target) {
            reasons.push("原文的数量上下限可能颠倒".into());
        }
        if changed_subject(statement, &target) {
            reasons.push("原文明示的主语代词可能有误".into());
        }
        if conditional
            && !has(
                &target,
                &[
                    "如果", "假如", "要是", "若", "除非", "只要", "只有", "一旦", "否则", "不然",
                    "的话", "就", "才", "前提",
                ],
            )
        {
            reasons.push("原文的条件关系可能遗漏".into());
        }
    }
    reasons
}

// Leave isolated acronyms, capitalized names and katakana names alone.
fn foreign(text: &str) -> bool {
    if text
        .chars()
        .filter(|c| matches!(c, '\u{3041}'..='\u{3096}'))
        .take(3)
        .count()
        == 3
    {
        return true;
    }
    let mut words = 0;
    let mut letters = 0;
    let mut lowercase = false;
    for word in text
        .split(|c: char| !c.is_ascii_alphabetic())
        .filter(|w| !w.is_empty())
    {
        words += 1;
        letters += word.len();
        lowercase |= word.as_bytes()[0].is_ascii_lowercase();
    }
    words >= 2 && letters >= 6 && lowercase
}

fn repeated(text: &str) -> bool {
    let chars: Vec<_> = text.chars().filter(|c| c.is_alphabetic()).collect();
    // Three consecutive copies of a phrase. Require longer runs for
    // stammering and two-character interjections common in dialogue.
    for width in 1..=16 {
        let copies = match width {
            1 => 6,
            2 => 4,
            _ => 3,
        };
        if width * copies > chars.len() {
            break;
        }
        if chars
            .windows(width * copies)
            .any(|s| s[width..] == s[..s.len() - width])
        {
            return true;
        }
    }
    false
}

pub(super) fn has(text: &str, phrases: &[&str]) -> bool {
    phrases.iter().any(|part| text.contains(part))
}

// Check only a few explicit, terminal assertions. A negative character in
// Chinese alone cannot tell us whether the original meaning was reversed.
fn reversed_statement(src: &str, dst: &str) -> bool {
    let end = dst.trim().trim_end_matches(['。', '！', '.', '!']);
    let ends = |s: &str, phrases: &[&str]| phrases.iter().any(|p| s.ends_with(p));
    if end.contains(['未', '没', '不', '非', '才']) {
        return false;
    }
    (ends(
        src,
        &[
            " is valid",
            " are valid",
            " remains valid",
            "は有効です",
            "は有効だ",
            "は有効",
        ],
    ) && ends(end, &["无效", "无效了", "失效了", "已失效", "已作废"]))
        || (ends(
            src,
            &[" is alive", " is still alive", "生きている", "生きています"],
        ) && ends(end, &["死了", "去世了", "已死亡", "已故"]))
}

fn changed_relative(src: &str, dst: &str) -> bool {
    let dst = dst.trim().trim_end_matches(['。', '！', '.', '!']);
    let pairs = [
        ("my older sister", "私の姉", "姐姐"),
        ("my younger sister", "私の妹", "妹妹"),
        ("my older brother", "私の兄", "哥哥"),
        ("my younger brother", "私の弟", "弟弟"),
    ];
    let Some((_, _, actual)) = pairs.iter().find(|(_, _, term)| dst.ends_with(term)) else {
        return false;
    };
    let Some(prefix) = dst.strip_suffix(actual) else {
        return false;
    };
    if !prefix.ends_with('我') && !prefix.ends_with("我的") {
        return false;
    }
    let noun = src
        .strip_suffix("です")
        .or_else(|| src.strip_suffix('だ'))
        .unwrap_or(src);
    pairs
        .iter()
        .any(|(en, ja, term)| term != actual && (src.ends_with(en) || noun.ends_with(ja)))
}

// Match an explicit singular grammatical subject, never infer an omitted
// Japanese pronoun or a person's gender from a name, role or honorific.
fn changed_subject(src: &str, dst: &str) -> bool {
    let dst = dst.trim_start();
    let reverse = match dst.chars().next() {
        Some('他')
            if !dst.contains('她')
                && !["他们", "他乡", "他人", "他日"]
                    .iter()
                    .any(|s| dst.starts_with(s)) =>
        {
            ("she ", "彼女は")
        }
        Some('她') if !dst.contains('他') && !dst.starts_with("她们") => ("he ", "彼は"),
        _ => return false,
    };
    if let Some(rest) = src.strip_prefix(reverse.0) {
        return !rest.split(|c: char| !c.is_ascii_alphabetic()).any(|s| {
            matches!(
                s,
                "he" | "him" | "his" | "she" | "her" | "hers" | "they" | "them"
            )
        });
    }
    src.strip_prefix(reverse.1)
        .is_some_and(|rest| !rest.contains('彼'))
}

const LOWER: &[&str] = &["至少", "最少", "不低于", "不少于", "以上", "起码"];
const UPPER: &[&str] = &["最多", "至多", "不超过", "以下", "顶多"];

fn reversed_bound(src: &str, dst: &str) -> bool {
    let Some(i) = src.find(|c: char| c.is_ascii_digit()) else {
        return false;
    };
    let after = src[i..]
        .trim_start_matches(|c: char| c.is_ascii_digit())
        .trim_start();
    if after.contains(|c: char| c.is_ascii_digit()) {
        return false;
    }
    let before = src[..i].trim_end();
    let jp = after.trim_start_matches([
        '人', '名', '個', '枚', '回', '本', '日', '年', '分', '時', '間', '台',
    ]);
    let lower = jp.starts_with("以上")
        || ["at least", "no fewer than", "no less than"]
            .iter()
            .any(|s| before.ends_with(s));
    let upper = jp.starts_with("以下")
        || ["at most", "no more than"]
            .iter()
            .any(|s| before.ends_with(s));
    (lower && has(dst, UPPER) && !has(dst, LOWER)) || (upper && has(dst, LOWER) && !has(dst, UPPER))
}

// Match only the idiom whose meaning is present in Chinese. A second
// negative in the same line still needs its own translation.
fn implicit_negative(source: &str, target: &str) -> bool {
    for (phrase, equivalents) in [
        ("no later than", &["最迟", "最晚"][..]),
        ("no more than", UPPER),
        ("no fewer than", LOWER),
        ("no less than", LOWER),
    ] {
        if source.contains(phrase) && has(target, equivalents) {
            return !cues(&source.replacen(phrase, "", 1)).0;
        }
    }
    if source.contains("ませんか") && has(target, &["一起", "好吗", "好么", "要不要"])
    {
        return !cues(&source.replacen("ませんか", "", 1)).0;
    }
    if target.contains("放心") && source.contains("心配しないで") {
        return !cues(&source.replacen("心配しないで", "", 1)).0;
    }
    if has(
        target,
        &[
            "只能", "只可", "只有", "仅能", "仅可", "仅有", "只剩", "仅剩",
        ],
    ) {
        if let Some((before, after)) = source.split_once("しか") {
            let clause = after
                .split(['。', '！', '？', '\n'])
                .next()
                .unwrap_or_default();
            if !clause.starts_with('し') && !cues(before).0 {
                for ending in ["ない", "なかった", "ません"] {
                    if clause.contains(ending) {
                        return !cues(&after.replacen(ending, "", 1)).0;
                    }
                }
            }
        }
    }
    false
}

fn cues(source: &str) -> (bool, bool) {
    // These fixed expressions are not negative conditions. Remove just
    // the expression, leaving independent clauses available for checking.
    let mut cleaned = std::borrow::Cow::Borrowed(source);
    for phrase in [
        "かもしれない",
        "かもしれません",
        "なければならない",
        "なければなりません",
        "ないといけない",
        "さようなら",
        "さよなら",
    ] {
        if cleaned.contains(phrase) {
            cleaned = std::borrow::Cow::Owned(cleaned.replace(phrase, " "));
        }
    }
    let source = &cleaned;
    let mut negative = has(
        source,
        &[
            "ない",
            "なかった",
            "なくて",
            "なければ",
            "ません",
            "ずに",
            "禁止",
        ],
    );
    let mut conditional = has(
        source,
        &[
            "もし",
            "たら",
            "れば",
            "なら",
            "場合",
            "as long as",
            "only when",
            "provided that",
        ],
    );
    for word in source.split(|c: char| !c.is_ascii_alphabetic() && !matches!(c, '\'' | '’')) {
        negative |= matches!(
            word,
            "not" | "never" | "cannot" | "nothing" | "nobody" | "without" | "no"
        ) || word.ends_with("n't")
            || word.ends_with("n’t");
        conditional |= word == "unless"
            || word == "if" && !has(source, &["as if", "know if", "wonder if", "ask if"]);
    }
    (negative, conditional)
}
