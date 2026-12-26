//! Local literal rules and translation diagnostics. Entry.source remains the patch key.
use crate::Term;
use aho_corasick::AhoCorasick;
use droplingo_core::{control_ranges, validate, Entry};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::BTreeMap;

mod aliases;
mod diagnostics;
mod semantics;
use aliases::Aliases;
pub use diagnostics::diagnose;
pub(crate) use diagnostics::diagnose_with;

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Rule {
    pub stage: String,
    pub from: String,
    pub to: String,
    pub enabled: bool,
    pub source_contains: String,
    pub speaker: String,
}

fn plain(text: &str) -> bool {
    !text
        .chars()
        .any(|c| c.is_ascii_digit() || c.is_control() || matches!(c, '[' | '{' | '%' | '\\'))
}

// Mask controls with a separator forbidden in all patterns. Keeping byte
// offsets intact lets us copy the original, including nested indices, verbatim.
fn prose(text: &str) -> Result<Cow<'_, str>, String> {
    let controls = control_ranges(text)?;
    if controls.is_empty() {
        return Ok(Cow::Borrowed(text));
    }
    let mut bytes = text.as_bytes().to_vec();
    for mut range in controls {
        if &text[range.clone()] == "\\" && matches!(bytes.get(range.end), Some(b'n' | b't' | b'r'))
        {
            range.end += 1;
        }
        bytes[range].fill(0);
    }
    Ok(Cow::Owned(
        String::from_utf8(bytes).expect("whole UTF-8 controls"),
    ))
}

type Changes<'a> = BTreeMap<usize, (usize, &'a str)>;

#[derive(Debug)]
pub struct RuleSet {
    rules: Vec<Rule>,
    literals: Option<AhoCorasick>,
    aliases: Option<Aliases>,
}

impl RuleSet {
    pub fn new(rules: &[Rule], terms: &[Term]) -> Result<Self, String> {
        if rules.len() > 500 {
            return Err("每个项目最多使用 500 条替换规则。".into());
        }
        for (index, rule) in rules.iter().enumerate() {
            if rule.from.chars().count() > 256
                || rule.to.chars().count() > 256
                || rule.speaker.chars().count() > 128
                || rule.source_contains.chars().count() > 128
            {
                return Err(format!(
                    "第 {} 条规则过长。查找、替换各限 256 字，条件各限 128 字。",
                    index + 1
                ));
            }
            if rule.enabled
                && (!matches!(rule.stage.as_str(), "pre" | "post")
                    || rule.from.trim().is_empty()
                    || rule.to.trim().is_empty()
                    || !plain(&rule.from)
                    || !plain(&rule.to))
            {
                return Err(format!(
                    "请检查第 {} 条规则的阶段和内容。查找、替换不能为空，也不能包含数字或控制符。",
                    index + 1
                ));
            }
        }
        let rules: Vec<_> = rules.iter().filter(|r| r.enabled).cloned().collect();
        let literals = if rules.is_empty() {
            None
        } else {
            Some(
                AhoCorasick::new(rules.iter().map(|r| &r.from))
                    .map_err(|_| "替换规则过大，无法建立索引。")?,
            )
        };
        Ok(Self {
            rules,
            literals,
            aliases: Aliases::new(terms)?,
        })
    }

    pub fn pre(&self, entry: &Entry) -> Result<String, String> {
        self.apply(entry, &entry.source, "pre")
    }

    pub fn post(&self, entry: &Entry, target: &str) -> Result<String, String> {
        self.apply(entry, target, "post")
    }

    /// Reviews start from a processed draft. Running user literals twice
    /// could expand an unchanged phrase on every pass.
    pub fn revision(&self, entry: &Entry, target: &str) -> Result<String, String> {
        self.apply(entry, target, "revision")
    }

    fn apply(&self, entry: &Entry, text: &str, stage: &str) -> Result<String, String> {
        let visible = prose(text)?;
        let mut changes = Changes::new();
        if let Some(matcher) = self.literals.as_ref().filter(|_| stage != "revision") {
            // Filter before resolving overlaps. A longer rule limited to a
            // different speaker must not suppress a shorter applicable rule.
            for hit in matcher.find_overlapping_iter(visible.as_ref()) {
                let rule = &self.rules[hit.pattern().as_usize()];
                if rule.stage != stage
                    || !rule.speaker.is_empty() && entry.speaker.as_ref() != Some(&rule.speaker)
                    || !entry.source.contains(&rule.source_contains)
                {
                    continue;
                }
                let best = changes.entry(hit.start()).or_insert((hit.end(), &rule.to));
                if hit.end() > best.0 {
                    *best = (hit.end(), &rule.to);
                }
            }
        }
        if stage == "pre" {
            if visible.starts_with('\u{feff}')
                && !visible.trim_start_matches('\u{feff}').trim().is_empty()
            {
                changes.entry(0).or_insert(('\u{feff}'.len_utf8(), ""));
            }
        } else {
            if let Some(aliases) = &self.aliases {
                aliases.collect(&prose(&entry.source)?, &visible, &mut changes);
            }
            // Only a single stray space before Chinese punctuation. Leave
            // indentation, pauses, ellipses and Western spacing alone.
            for (i, _) in visible.match_indices(' ') {
                if visible[..i].ends_with(|c| matches!(c, '\u{3400}'..='\u{9fff}'))
                    && visible[i + 1..].starts_with(['，', '。', '！', '？', '；', '：', '、'])
                {
                    changes.entry(i).or_insert((i + 1, ""));
                }
            }
        }
        let mut result = String::with_capacity(text.len());
        let mut cursor = 0;
        for (start, (end, replacement)) in changes {
            // The core validator checks digit groups, but changing a sign
            // or decimal separator can change a value without touching them.
            if start < cursor
                || text.as_bytes().get(end).is_some_and(u8::is_ascii_digit)
                    && text[..end].ends_with(['+', '-', '−', '.', ',', ':', '/'])
            {
                continue;
            }
            result.push_str(&text[cursor..start]);
            result.push_str(replacement);
            if result.len() > crate::MAX_BODY as usize {
                return Err("替换后的文本过长，请检查替换规则。".into());
            }
            cursor = end;
        }
        result.push_str(&text[cursor..]);
        validate(&entry.source, &result)?;
        Ok(result)
    }
}
