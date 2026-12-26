use crate::context::{excerpt, tokens};
use crate::{item, prompts, OpenAiTranslator, Term};
use droplingo_core::{validate, Entry, Kind, CANCELLED};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

mod scan;
pub use scan::{candidates, Candidate, MAX_CANDIDATES};

const BATCH_SIZE: usize = 32;

/// One excerpt-only request if no candidates survive, excluding HTTP retries.
pub fn analysis_calls(count: usize) -> usize {
    count.min(MAX_CANDIDATES).div_ceil(BATCH_SIZE).max(1)
}

#[derive(Deserialize)]
struct Analysis {
    terms: Vec<Term>,
    world: String,
}

impl OpenAiTranslator {
    pub fn analyze(
        &self,
        entries: &[Entry],
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(Vec<Term>, String), String> {
        if entries.is_empty() {
            return Ok((Vec::new(), String::new()));
        }
        let found = candidates(entries, cancelled)?;
        let calls = analysis_calls(found.len());
        let mut excerpts = vec![Vec::new(); calls];
        for (i, mut row) in sample(entries, cancelled)?.into_iter().enumerate() {
            let items = &mut excerpts[i % calls];
            row["id"] = json!(items.len());
            items.push(row);
        }
        let cast: HashSet<_> = found
            .iter()
            .filter(|c| c.kind == "character")
            .map(|c| c.source.as_str())
            .collect();
        let mut merged = Merged::default();
        for (round, items) in excerpts.into_iter().enumerate() {
            if cancelled() {
                return Err(CANCELLED.into());
            }
            let start = round * BATCH_SIZE;
            let batch = &found[start..found.len().min(start + BATCH_SIZE)];
            if batch.is_empty() && items.is_empty() {
                continue;
            }
            let result = self.complete(
                prompts::analysis(self.variant),
                json!({"task":"analyze","items":items,"candidates":batch}),
                cancelled,
            )?;
            let answer = Analysis::parse(result, batch, &items)?;
            for mut term in answer.terms {
                if cast.contains(term.source.trim()) {
                    term.kind = "character".into();
                }
                merged.add_term(term);
            }
            merged.add_world(&answer.world);
        }
        merged.terms.truncate(MAX_CANDIDATES);
        Ok((merged.terms, merged.world))
    }
}

impl Analysis {
    fn parse(result: Value, batch: &[Candidate], items: &[Value]) -> Result<Self, String> {
        let mut answer: Self =
            serde_json::from_value(result).map_err(|_| "模型返回的术语分析格式无效。")?;
        if !valid(&answer.world, 2000) || answer.terms.len() > 128 {
            return Err("模型返回的术语分析过长或含无效字符。".into());
        }
        let evidence: Vec<_> = items
            .iter()
            .filter_map(|r| r["source"].as_str())
            .flat_map(scan::visible)
            .chain(batch.iter().map(|c| c.context.as_str()))
            .collect();
        let proposed = !answer.terms.is_empty();
        answer.terms.retain(|term| {
            valid_term(term)
                && (batch.iter().any(|c| c.source == term.source)
                    || evidence.iter().any(|s| {
                        s.match_indices(&term.source)
                            .any(|(start, m)| scan::whole_word(s, start, start + m.len()))
                    }))
        });
        if proposed && answer.terms.is_empty() {
            return Err("模型返回的术语均无效或未在本批候选和节选中出现，请重试。".into());
        }
        Ok(answer)
    }
}

#[derive(Default)]
struct Merged {
    terms: Vec<Term>,
    positions: HashMap<String, usize>,
    world: String,
    facts: HashSet<String>,
}

impl Merged {
    // The first grounded recommendation wins. Keep other translations
    // selectable instead of silently losing them.
    fn add_term(&mut self, mut term: Term) {
        let mut alternatives = std::mem::take(&mut term.alternatives);
        let index = *self
            .positions
            .entry(term.source.trim().to_owned())
            .or_insert(self.terms.len());
        if index == self.terms.len() {
            self.terms.push(term);
        } else {
            if self.terms[index].note.is_empty() {
                self.terms[index].note = term.note;
            }
            alternatives.insert(0, term.target);
        }
        let kept = &mut self.terms[index];
        for alt in alternatives {
            if kept.alternatives.len() < 12
                && alt != kept.target
                && !kept.alternatives.contains(&alt)
            {
                kept.alternatives.push(alt);
            }
        }
    }

    fn add_world(&mut self, world: &str) {
        const LIMIT: usize = 512;
        for fact in world
            .split_inclusive(['。', '！', '？', '\n'])
            .map(str::trim)
        {
            if self.world.chars().count() == LIMIT {
                break;
            }
            if fact.is_empty() || !self.facts.insert(fact.to_owned()) {
                continue;
            }
            if !self.world.is_empty() && !self.world.ends_with(['。', '！', '？']) {
                self.world.push('。');
            }
            self.world
                .push_str(excerpt(fact, LIMIT - self.world.chars().count()));
        }
    }
}

fn valid(s: &str, count: usize) -> bool {
    s.chars().count() <= count
        && !s
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
}

fn valid_term(term: &Term) -> bool {
    matches!(term.kind.as_str(), "character" | "term")
        && term.source.chars().any(char::is_alphabetic)
        && valid(&term.source, 256)
        && valid(&term.target, 256)
        && valid(&term.note, 512)
        && term.alternatives.len() <= 12
        && validate(&term.source, &term.target).is_ok()
        && term
            .alternatives
            .iter()
            .all(|alt| valid(alt, 256) && validate(&term.source, alt).is_ok())
}

/// Prioritize character declarations and spread short excerpts over the whole
/// game. Limit the total sample as well as each string, including speaker IDs.
fn sample(entries: &[Entry], cancelled: &dyn Fn() -> bool) -> Result<Vec<Value>, String> {
    let mut cast = HashSet::new();
    let mut slots = Vec::new();
    for (i, entry) in entries.iter().enumerate() {
        if i % 1024 == 0 && cancelled() {
            return Err(CANCELLED.into());
        }
        if entry.kind == Kind::Character && cast.insert(&entry.source) {
            slots.push(i);
            if slots.len() == 24 {
                break;
            }
        }
    }
    let n = entries.len().min(64);
    for k in 0..n {
        // Interleave both ends so a large opening never crowds out the finale.
        let step = if k % 2 == 0 { k / 2 } else { n - 1 - k / 2 };
        slots.push(step * (entries.len() - 1) / n.saturating_sub(1).max(1));
    }
    let mut seen = HashSet::new();
    let mut selected = Vec::new();
    let mut remaining = 3600usize;
    let mut cast_remaining = 1400usize;
    for index in slots {
        let entry = &entries[index];
        let source = scan::snippet(&entry.source, 0, 160);
        let speaker = entry.speaker.as_deref().map(|s| excerpt(s, 48));
        if source.is_empty() || !seen.insert((source, speaker)) {
            continue;
        }
        let value = item(0, source, entry.kind, speaker);
        let cost = tokens(&value.to_string()) + 3;
        if cost > remaining || entry.kind == Kind::Character && cost > cast_remaining {
            continue;
        }
        remaining -= cost;
        if entry.kind == Kind::Character {
            cast_remaining -= cost;
        }
        selected.push(value);
    }
    Ok(selected)
}
