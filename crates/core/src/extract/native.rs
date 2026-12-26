//! Collect native translations independently of the default-language patch table.
//! Keys must come from the game itself. Locale names, fonts and language buttons
//! alone say nothing about whether any matching text has been translated.
use super::{lexer, Entry, Kind, Token};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeChinese {
    pub status: &'static str,
    pub language: String,
    pub story_total: usize,
    pub story_matched: usize,
    pub story_translated: usize,
    pub strings_matched: usize,
    pub strings_translated: usize,
    pub empty: usize,
    pub unchanged: usize,
    pub has_switch: bool,
    pub has_font: bool,
    pub limited: bool,
}

impl Default for NativeChinese {
    fn default() -> Self {
        Self {
            status: "none",
            language: String::new(),
            story_total: 0,
            story_matched: 0,
            story_translated: 0,
            strings_matched: 0,
            strings_translated: 0,
            empty: 0,
            unchanged: 0,
            has_switch: false,
            has_font: false,
            limited: false,
        }
    }
}

fn chinese(name: &str) -> bool {
    name.len() <= 48
        && matches!(
            name.to_ascii_lowercase().replace('-', "_").as_str(),
            "chinese"
                | "schinese"
                | "tchinese"
                | "simplified_chinese"
                | "traditional_chinese"
                | "chinese_simplified"
                | "chinese_traditional"
                | "zh"
                | "zh_cn"
                | "zh_tw"
                | "zh_hans"
                | "zh_hant"
                | "zh_hk"
                | "zh_hans_cn"
                | "zh_hant_tw"
                | "cn"
                | "简体中文"
                | "繁體中文"
                | "繁体中文"
                | "中文"
        )
}

fn tl_locale(path: &str) -> Option<&str> {
    let mut parts = path.split(['/', '!', '\\']);
    parts.find(|part| part.eq_ignore_ascii_case("tl"))?;
    parts.next().filter(|name| chinese(name))
}

pub(crate) fn localized_font(path: &str) -> bool {
    tl_locale(path).is_some()
        && path.rsplit_once('.').is_some_and(|(_, ext)| {
            ext.eq_ignore_ascii_case("ttf")
                || ext.eq_ignore_ascii_case("otf")
                || ext.eq_ignore_ascii_case("ttc")
        })
}

#[derive(Default)]
struct Catalog {
    story: HashMap<String, String>,
    strings: HashMap<String, String>,
}

#[derive(Default)]
pub(crate) struct Survey {
    // The index refers to the entry list before exclusions or flow additions.
    original: HashMap<String, usize>,
    locales: BTreeMap<String, Catalog>,
    switch: bool,
    bytes: usize,
    ambiguous: bool,
    limited: bool,
}

#[derive(Default)]
pub(super) struct Block {
    header: Option<(usize, String, String)>,
    old: Option<String>,
}

fn value(token: Token<'_>, say: bool) -> Option<String> {
    let body = token.literal()?;
    if token.raw() {
        Some(body.to_owned())
    } else {
        lexer::decode(body, say)
    }
}

impl Survey {
    // An excessive translation table degrades the recommendation, never the scan.
    fn reserve(&mut self, n: usize) -> bool {
        self.bytes = self.bytes.saturating_add(n + 112);
        self.limited |= self.bytes > (64 << 20);
        !self.limited
    }

    pub(super) fn file(&mut self, path: &str) -> Block {
        if let Some(name) = tl_locale(path) {
            self.locale(name);
        }
        Block::default()
    }

    fn locale(&mut self, name: &str) {
        if self.locales.len() >= 32 && !self.locales.contains_key(name) {
            self.limited = true;
        } else {
            self.locales.entry(name.to_owned()).or_default();
        }
    }

    pub(super) fn original(&mut self, t: &[Token<'_>], entries: &[Entry], start: usize) {
        if self.limited {
            return;
        }
        if !self.switch {
            self.switch = t.windows(4).any(|w| {
                w[0].code == "Language"
                    && w[1].code == "("
                    && w[2].literal().is_some_and(chinese)
                    && w[3].code == ")"
            });
        }
        let Some(index) = entries[start..]
            .iter()
            .position(|e| matches!(e.kind, Kind::Dialogue | Kind::Narration))
        else {
            return;
        };
        // Both explicit source IDs and the IDs preserved by the isolated
        // decompiler follow a say string (possibly after nointeract).
        let Some(i) = super::say_index(t) else {
            return;
        };
        for w in t[i + 1..].windows(2) {
            if w[0].code != "id" || !w[1].word() {
                continue;
            }
            if self.reserve(w[1].code.len())
                && self
                    .original
                    .insert(w[1].code.to_owned(), start + index)
                    .is_some()
            {
                self.ambiguous = true;
            }
            break;
        }
    }

    pub(super) fn statement(&mut self, block: &mut Block, indent: usize, t: &[Token<'_>]) {
        if self.limited {
            return;
        }
        if block
            .header
            .as_ref()
            .is_some_and(|(base, ..)| indent <= *base)
        {
            *block = Block::default();
        }
        if t.len() == 4 && t[0].code == "translate" && t[3].code == ":" && chinese(t[1].code) {
            let name = t[1].code;
            self.locale(name);
            let id = t[2].code;
            if !matches!(id, "python" | "style" | "None") && self.reserve(id.len()) {
                block.header = Some((indent, name.to_owned(), id.to_owned()));
            }
            return;
        }
        let Some((_, lang, id)) = &block.header else {
            return;
        };
        let strings = id == "strings";
        let (key, text) = if strings {
            if t.len() != 2 {
                block.old = None;
                return;
            }
            match t[0].code {
                "old" => {
                    block.old = value(t[1], false);
                    return;
                }
                "new" => match (block.old.take(), value(t[1], false)) {
                    (Some(key), Some(text)) => (key, text),
                    _ => return,
                },
                _ => return,
            }
        } else {
            // Ignore Python and other statements in translation blocks.
            let Some(text) = super::say_index(t).and_then(|i| value(t[i], true)) else {
                return;
            };
            (id.clone(), text)
        };
        if !self.reserve(key.len() + text.len()) {
            return;
        }
        let Some(group) = self.locales.get_mut(lang) else {
            return;
        };
        let map = if strings {
            &mut group.strings
        } else {
            &mut group.story
        };
        if map.insert(key, text).is_some() {
            self.ambiguous = true;
        }
    }

    pub(crate) fn finish(
        self,
        entries: &[Entry],
        has_font: bool,
        stop: &dyn Fn() -> bool,
    ) -> Result<NativeChinese, String> {
        let limited = self.limited || self.ambiguous;
        let mut best = NativeChinese {
            story_total: self.original.len(),
            has_switch: self.switch,
            has_font,
            limited,
            ..Default::default()
        };
        if self.locales.is_empty() {
            return Ok(best);
        }
        let mut sources = HashSet::new();
        let mut dialogue = 0;
        for e in entries {
            if stop() {
                return Err(crate::SCAN_CANCELLED.into());
            }
            sources.insert(e.source.as_str());
            dialogue += usize::from(matches!(e.kind, Kind::Dialogue | Kind::Narration));
        }
        let mut highest = None;
        for (lang, group) in self.locales {
            let mut n = NativeChinese {
                story_total: self.original.len(),
                language: lang,
                has_switch: self.switch,
                has_font,
                limited,
                ..Default::default()
            };
            for (id, text) in group.story {
                if stop() {
                    return Err(crate::SCAN_CANCELLED.into());
                }
                if let Some(&index) = self.original.get(&id) {
                    n.story_matched += 1;
                    if n.count(&entries[index].source, &text) {
                        n.story_translated += 1
                    }
                }
            }
            for (key, text) in group.strings {
                if stop() {
                    return Err(crate::SCAN_CANCELLED.into());
                }
                if sources.contains(key.as_str()) {
                    n.strings_matched += 1;
                    if n.count(&key, &text) {
                        n.strings_translated += 1
                    }
                }
            }
            // Require known IDs for most dialogue, including unlabelled source
            // lines in the denominator. Matching IDs alone may be a blank template.
            let total = dialogue.max(n.story_total);
            n.status = if !limited
                && total > 0
                && n.story_matched * 10 >= total * 9
                && n.story_translated * 100 >= total * 85
            {
                "likely"
            } else if n.story_translated + n.strings_translated > 0 {
                "partial"
            } else {
                "unknown"
            };
            let score = (
                n.status == "likely",
                n.story_translated,
                n.strings_translated,
                n.story_matched,
                n.strings_matched,
            );
            if highest.is_none_or(|previous| score > previous) {
                best = n;
                highest = Some(score);
            }
        }
        Ok(best)
    }
}

impl NativeChinese {
    fn count(&mut self, source: &str, text: &str) -> bool {
        let text = text.trim();
        if text.is_empty() {
            self.empty += 1;
            return false;
        }
        if text == source.trim() {
            self.unchanged += 1;
            return false;
        }
        text.chars().any(|c| {
            matches!(c, '\u{3007}'
            | '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}'
            | '\u{F900}'..='\u{FAFF}' | '\u{20000}'..='\u{2FA1F}')
        })
    }
}

#[cfg(test)]
mod lycoris;
