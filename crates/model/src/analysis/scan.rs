use crate::context::excerpt;
use aho_corasick::AhoCorasick;
use droplingo_core::{control_ranges, Entry, Kind, CANCELLED};
use serde::Serialize;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

pub const MAX_CANDIDATES: usize = 512;
const MAX_WORDS: usize = 16384;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Candidate {
    pub source: String,
    pub kind: String,
    pub count: usize,
    pub context: String,
}

/// Never concatenate the visible parts around a variable or a tag. A malformed
/// control makes even the end of the visible text uncertain, so skip that row.
pub(super) fn visible(source: &str) -> impl Iterator<Item = &str> {
    let end = source.len();
    let mut start = 0;
    control_ranges(source)
        .unwrap_or_else(|_| std::iter::once(0..end).collect())
        .into_iter()
        .chain(std::iter::once(end..end))
        .filter_map(move |range| {
            let text = &source[start..range.start];
            start = range.end;
            (!text.is_empty()).then_some(text)
        })
}

/// Japanese terms can be adjacent, but "Prince" in "Princess" is not evidence.
pub(super) fn whole_word(text: &str, start: usize, end: usize) -> bool {
    let latin = |c: char| c.is_ascii_alphanumeric();
    !(text[start..].starts_with(latin) && text[..start].ends_with(latin)
        || text[..end].ends_with(latin) && text[end..].starts_with(latin))
}

/// Discard cropped Latin fragments at either edge of the sample. Otherwise
/// a model could submit them as names that pass the whole-word check.
pub(super) fn snippet(text: &str, start: usize, limit: usize) -> &str {
    let latin = |c: char| c.is_ascii_alphanumeric();
    let mut part = excerpt(&text[start..], limit);
    let end = start + part.len();
    if text[..start].ends_with(latin) {
        part = part.trim_start_matches(latin);
    }
    if text[end..].starts_with(latin) {
        part = part.trim_end_matches(latin);
    }
    part.trim()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Script {
    Latin,
    Katakana,
    Han,
    Hiragana,
    Other,
}

fn script(ch: char) -> Script {
    match ch {
        'a'..='z' | 'A'..='Z' | '0'..='9' => Script::Latin,
        'ァ'..='ヺ' | 'ー' | 'ｦ'..='ﾟ' => Script::Katakana,
        '㐀'..='鿿' | '々' => Script::Han,
        'ぁ'..='ゖ' => Script::Hiragana,
        _ => Script::Other,
    }
}

fn common(word: &str) -> bool {
    static STOP: LazyLock<HashSet<&str>> = LazyLock::new(|| {
        "am an as at by do go he if in is it me my no of oh on or so to up us we
         the and but you your they their that this was were are has have had she her
         him his our for from with what how where when why who there here can not just
         now yes don't i'm will would could should then out into get let hello hey well
         wait more all too about know want like one did does take meet see look come
         です ます から では いる ない する した この その それ これ だけ こと でも って"
            .split_whitespace()
            .collect()
    });
    if word.starts_with(|c: char| c.is_ascii_uppercase()) {
        STOP.contains(word.to_ascii_lowercase().as_str())
    } else {
        STOP.contains(word)
    }
}

/// Emit exact spellings, including adjacent capitalized words in a name.
/// Script boundaries isolate e.g. 王都 and ルナベル in 王都のルナベルへ.
fn words<'a>(text: &'a str, mut emit: impl FnMut(&'a str, bool)) {
    let mut chars = text.char_indices().peekable();
    let mut title: Option<(usize, usize)> = None;
    while let Some((start, first)) = chars.next() {
        let group = script(first);
        if group == Script::Other {
            continue;
        }
        while chars
            .next_if(|&(_, c)| {
                script(c) == group
                    || group == Script::Latin && matches!(c, '-' | '\'' | '’')
                    || group == Script::Katakana && c == '・'
            })
            .is_some()
        {}
        let end = chars.peek().map_or(text.len(), |(i, _)| *i);
        let raw = text[start..end].trim_end_matches(['-', '\'', '’', '・']);
        let word = raw
            .strip_suffix("'s")
            .or_else(|| raw.strip_suffix("’s"))
            .unwrap_or(raw);
        let skip = !(2..=64).contains(&word.chars().take(65).count())
            || group == Script::Latin
                && (!first.is_ascii_alphabetic() || word.len() < 3 && !first.is_ascii_uppercase())
            || common(word);
        // Keep a contiguous title as one suggestion. An individual component
        // still qualifies when it is also used on its own elsewhere.
        if let Some((begin, last)) = title.take() {
            if !skip && first.is_ascii_uppercase() && &text[last..start] == " " && end - begin <= 64
            {
                title = Some((begin, start + word.len()));
                continue;
            }
            emit(&text[begin..last], true);
        }
        if skip {
            continue;
        }
        if first.is_ascii_uppercase() {
            title = Some((start, start + word.len()));
        } else {
            emit(word, group == Script::Katakana);
        }
    }
    if let Some((begin, end)) = title {
        emit(&text[begin..end], true);
    }
}

#[derive(Default)]
struct Word {
    hits: usize,
    proper: bool,
    first: usize,
}

/// Bound the vocabulary even when every row contains a unique generated ID.
/// Misra-Gries counts are only for selection. Recount the final shortlist
/// against visible text so the numbers sent to the model are exact.
pub fn candidates(
    entries: &[Entry],
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<Candidate>, String> {
    let mut cast = HashMap::new();
    let mut freq = HashMap::<&str, Word>::new();
    for (index, entry) in entries.iter().enumerate() {
        if index % 256 == 0 && cancelled() {
            return Err(CANCELLED.into());
        }
        for text in visible(&entry.source) {
            if entry.kind == Kind::Character {
                let name = text.trim();
                if cast.len() < MAX_CANDIDATES
                    && name.chars().take(65).count() <= 64
                    && name.chars().any(char::is_alphabetic)
                    && !name.chars().any(char::is_control)
                {
                    cast.entry(name).or_insert(index);
                }
                continue;
            }
            words(text, |word, proper| {
                if freq.len() == MAX_WORDS && !freq.contains_key(word) {
                    freq.retain(|_, w| {
                        w.hits -= 1;
                        w.hits > 0
                    });
                    return;
                }
                let w = freq.entry(word).or_insert(Word {
                    first: index,
                    proper,
                    ..Word::default()
                });
                w.hits += 1;
            });
        }
    }
    if cancelled() {
        return Err(CANCELLED.into());
    }
    let mut names: Vec<_> = cast.keys().copied().collect();
    names.sort_unstable_by_key(|name| (cast[name], *name));
    let mut ranked: Vec<_> = freq
        .into_iter()
        .filter(|(name, w)| (w.proper || w.hits >= 2) && !cast.contains_key(name))
        .collect();
    ranked.sort_unstable_by_key(|(name, w)| {
        (
            Reverse(w.hits * if w.proper { 4 } else { 1 }),
            w.first,
            *name,
        )
    });
    names.extend(
        ranked
            .into_iter()
            .take(MAX_CANDIDATES - cast.len())
            .map(|(name, _)| name),
    );
    if names.is_empty() {
        return Ok(Vec::new());
    }

    let matcher = AhoCorasick::new(&names).map_err(|_| "无法索引候选术语。")?;
    let mut voices = HashMap::new();
    let mut result = Vec::new();
    for (id, name) in names.into_iter().enumerate() {
        let kind = if let Some(&i) = cast.get(name) {
            if let Some(speaker) = entries[i].speaker.as_deref() {
                voices.insert(speaker, id);
            }
            "character"
        } else {
            "term"
        };
        result.push(Candidate {
            source: name.to_owned(),
            kind: kind.into(),
            count: 0,
            context: String::new(),
        });
    }
    for (index, entry) in entries.iter().enumerate() {
        if index % 256 == 0 && cancelled() {
            return Err(CANCELLED.into());
        }
        for text in visible(&entry.source) {
            if entry.kind == Kind::Dialogue && !text.trim().is_empty() {
                if let Some(id) = entry.speaker.as_deref().and_then(|s| voices.remove(s)) {
                    result[id].context = snippet(text.trim(), 0, 80).to_owned();
                }
            }
            for hit in matcher.find_overlapping_iter(text) {
                if !whole_word(text, hit.start(), hit.end()) {
                    continue;
                }
                let candidate = &mut result[hit.pattern().as_usize()];
                candidate.count += 1;
                if candidate.context.is_empty() && entry.kind != Kind::Character {
                    let before = &text[..hit.start()];
                    let start = before.char_indices().rev().nth(15).map_or(0, |(i, _)| i);
                    candidate.context = snippet(text, start, 80).to_owned();
                }
            }
        }
    }
    Ok(result)
}
