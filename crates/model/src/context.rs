//! Precompute stable source IDs and a compact predecessor graph once per job.
//! Model requests never serialize paths, line numbers or raw label names.
use aho_corasick::{AhoCorasick, MatchKind};
use droplingo_core::{Entry, Kind, Scene, CANCELLED};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

mod memory;
mod prefix;
mod window;
mod wire;
pub(super) use wire::wire;

/// An anchored excerpt or an expert's replacement for that excerpt.
/// Empty text suppresses the automatic note without changing any source.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryNote {
    pub id: usize,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Term {
    pub source: String,
    pub target: String,
    pub alternatives: Vec<String>,
    pub note: String,
    pub kind: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Options {
    pub mode: String,
    pub style: String,
    pub prompt: String,
    pub terms: Vec<Term>,
    pub budget: usize,
    pub batch_size: usize,
    pub concurrency: usize,
    pub review: bool,
    pub polish: bool,
    pub rules: Vec<crate::rules::Rule>,
    pub world: String,
    pub examples: bool,
    pub memory: bool,
    pub memory_notes: Vec<MemoryNote>,
    pub reuse: bool,
    pub warmup: bool,
    pub shared_ui: bool,
    pub memory_source: String,
    pub references: bool,
    pub compact_context: bool,
    pub semantic_review: bool,
    #[serde(skip_serializing_if = "default_retries")]
    pub repair_retries: usize,
    #[serde(skip_serializing_if = "default_threshold")]
    pub breaker_threshold: usize,
    #[serde(skip_serializing_if = "enabled")]
    pub auto_repair: bool,
    /// Comparison fixture only. Real workspaces always protect the first pass.
    #[serde(skip)]
    pub study_plain_first_pass: bool,
}

fn default_retries(n: &usize) -> bool {
    *n == 2
}
fn default_threshold(n: &usize) -> bool {
    *n == 3
}
fn enabled(b: &bool) -> bool {
    *b
}

impl Default for Options {
    fn default() -> Self {
        Self {
            mode: "fast".into(),
            style: "自然流畅".into(),
            prompt: String::new(),
            terms: Vec::new(),
            budget: 4096,
            batch_size: 24,
            concurrency: 1,
            review: false,
            polish: false,
            rules: Vec::new(),
            world: String::new(),
            examples: true,
            memory: true,
            memory_notes: Vec::new(),
            reuse: true,
            warmup: true,
            shared_ui: true,
            memory_source: String::new(),
            references: false,
            compact_context: true,
            semantic_review: true,
            repair_retries: 2,
            breaker_threshold: 3,
            auto_repair: true,
            study_plain_first_pass: false,
        }
    }
}

impl Options {
    fn compact(&self) -> bool {
        self.mode != "expert" || self.compact_context
    }
}

#[derive(Debug)]
pub struct Batch {
    pub ids: Vec<usize>,
}

#[derive(Debug)]
pub struct Plan {
    pub unique: Vec<usize>,
    pub batches: Vec<Batch>,
    positions: Vec<Position>,
    others: HashMap<usize, Vec<usize>>,
    cast: HashMap<String, Mention>,
    terms: Vec<Term>,
    mentions: HashMap<usize, Vec<Mention>>,
    memory: memory::History,
    references: HashMap<usize, (String, String)>,
    semantic_review: bool,
    core: Vec<usize>,
    language: &'static str,
}

#[derive(Debug)]
struct Position {
    id: usize,
    branch: usize,
    previous: Option<usize>,
    prefix: prefix::Prefix,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Mention {
    Term(usize),
    Character(usize),
}

// Approximation independent of the selected provider's tokenizer. Estimate
// non-ASCII characters individually and reserve room for the fixed instructions.
pub(super) fn tokens(text: &str) -> usize {
    let mut words = 0usize;
    let mut symbols = 0;
    for c in text.chars() {
        if c.is_ascii_alphanumeric() || c == ' ' {
            words += 1usize;
        } else {
            symbols += 1;
        }
    }
    symbols + words.div_ceil(3)
}

pub(super) fn excerpt(text: &str, chars: usize) -> &str {
    text.char_indices()
        .nth(chars)
        .map_or(text, |(end, _)| &text[..end])
}

fn item_cost(entry: &Entry, review: bool) -> usize {
    let source = tokens(&entry.source);
    let speaker = entry.speaker.as_deref().map_or(0, tokens);
    36 + speaker + source + if review { source + 8 } else { 0 }
}

fn fixed_cost(opt: &Options) -> usize {
    let envelope = serde_json::json!({
        "task":"translate", "items":[],
        "context":{"style":opt.style,"prompt":opt.prompt,"routes":[],"terms":[]}
    });
    crate::prompts::reserve(opt) + tokens(&envelope.to_string())
}

// Favor distinct routes and speakers when a repeated cue has hundreds of
// occurrences. For uses on the same route, compare both neighbors.
fn record_other(
    others: &mut HashMap<usize, Vec<usize>>,
    entries: &[Entry],
    scenes: &[Scene],
    id: usize,
    first: usize,
    current: usize,
) {
    let route = |i: usize| {
        (
            scenes[i].branch,
            &scenes[i].name,
            &entries[i].file,
            entries[i].kind,
            &entries[i].speaker,
        )
    };
    let neighbors = |i: usize| {
        let prev = scenes[i]
            .previous
            .and_then(|p| entries.get(p))
            .map(|e| &e.source);
        let next = scenes
            .get(i + 1)
            .filter(|s| s.previous == Some(i) && s.branch == scenes[i].branch)
            .map(|_| &entries[i + 1].source);
        (prev, next)
    };
    let same = |i: usize| route(i) == route(current) && neighbors(i) == neighbors(current);
    if same(first) {
        return;
    }
    let selected = others.entry(id).or_default();
    if selected.iter().any(|&i| same(i)) {
        return;
    }
    if selected.len() < 3 {
        selected.push(current);
    } else if route(current) != route(first)
        && !selected.iter().any(|&i| route(current) == route(i))
    {
        if let Some(slot) = selected.iter().enumerate().position(|(pos, &i)| {
            route(i) == route(first) || selected[..pos].iter().any(|&j| route(i) == route(j))
        }) {
            selected[slot] = current;
        }
    }
}

impl Plan {
    pub fn new(entries: &[Entry], scenes: &[Scene], opt: &Options) -> Result<Self, String> {
        Self::new_cancellable(entries, scenes, opt, &|| false)
    }

    pub fn new_cancellable(
        entries: &[Entry],
        scenes: &[Scene],
        opt: &Options,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Self, String> {
        Self::build(entries, scenes, opt, cancelled, true)
    }

    /// Opening a draft or validating a local edit needs the glossary and
    /// stable IDs only. Old drafts may exceed the latest prompt budget.
    pub fn for_editing(
        entries: &[Entry],
        scenes: &[Scene],
        opt: &Options,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Self, String> {
        Self::build(entries, scenes, opt, cancelled, false)
    }

    fn build(
        entries: &[Entry],
        scenes: &[Scene],
        opt: &Options,
        cancelled: &dyn Fn() -> bool,
        schedule_batches: bool,
    ) -> Result<Self, String> {
        if entries.is_empty() || scenes.len() != entries.len() {
            return Err("没有可翻译条目或场景信息不完整，请重新扫描。".into());
        }
        if schedule_batches
            && (!(1..=64).contains(&opt.batch_size) || !(512..=16384).contains(&opt.budget))
        {
            return Err("批次条数或上下文预算超出范围。".into());
        }
        let mut plan = Self {
            unique: Vec::new(),
            batches: Vec::new(),
            positions: Vec::with_capacity(entries.len()),
            others: HashMap::new(),
            cast: HashMap::new(),
            terms: opt.terms.clone(),
            mentions: HashMap::new(),
            memory: memory::History::default(),
            references: HashMap::new(),
            semantic_review: opt.mode == "quality" || opt.mode == "expert" && opt.semantic_review,
            core: Vec::new(),
            language: crate::prompts::project_language(entries),
        };
        let mut seen = HashMap::new();
        let mut names = HashMap::new();
        let mut patterns = Vec::new();
        for (id, term) in opt.terms.iter().enumerate() {
            if term.source.trim().is_empty() || term.target.trim().is_empty() {
                return Err("请补全术语原文和译名。".into());
            }
            names.insert(term.source.as_str(), Mention::Term(id));
            patterns.push((term.source.as_str(), Mention::Term(id)));
        }
        for (i, (entry, scene)) in entries.iter().zip(scenes).enumerate() {
            if i % 512 == 0 && cancelled() {
                return Err(CANCELLED.into());
            }
            let id = *seen
                .entry(entry.source.as_str())
                .or_insert(plan.unique.len());
            if id == plan.unique.len() {
                plan.unique.push(i);
            } else {
                record_other(&mut plan.others, entries, scenes, id, plan.unique[id], i);
            }
            if entry.kind == Kind::Character {
                let mention = *names.entry(&entry.source).or_insert_with(|| {
                    let mention = Mention::Character(id);
                    // Bound the auxiliary character matcher on generated scripts.
                    // Direct lookup by speaker remains available for the entire cast.
                    if patterns.len() < opt.terms.len() + 4096 && entry.source.len() <= 256 {
                        patterns.push((&entry.source, mention));
                    }
                    mention
                });
                if let Some(speaker) = &entry.speaker {
                    plan.cast.insert(speaker.clone(), mention);
                }
            }
            plan.positions.push(Position {
                id,
                branch: scene.branch,
                previous: scene.previous.filter(|&p| p < entries.len() && p != i),
                prefix: Default::default(),
            });
        }
        drop(seen);
        if !patterns.is_empty() {
            let matcher = AhoCorasick::builder()
                .match_kind(MatchKind::LeftmostLongest)
                .build(patterns.iter().map(|(source, _)| source))
                .map_err(|_| "术语表过大，无法索引。")?;
            for (id, &i) in plan.unique.iter().enumerate() {
                if id % 512 == 0 && cancelled() {
                    return Err(CANCELLED.into());
                }
                let src = &entries[i].source;
                let mut hits = matcher.find_iter(src).peekable();
                if hits.peek().is_none() {
                    continue;
                }
                let mut controls = droplingo_core::control_ranges(src)?.into_iter().peekable();
                for hit in hits {
                    while controls.next_if(|r| r.end <= hit.start()).is_some() {}
                    if controls.peek().is_some_and(|r| r.start < hit.end())
                        && hit.len() != src.len()
                    {
                        continue;
                    }
                    let (term, mention) = patterns[hit.pattern().as_usize()];
                    let word = |b: &u8| b.is_ascii_alphanumeric() || *b == b'_';
                    if term.as_bytes().first().is_some_and(word)
                        && src.as_bytes()[..hit.start()].last().is_some_and(word)
                        || term.as_bytes().last().is_some_and(word)
                            && src.as_bytes()[hit.end()..].first().is_some_and(word)
                    {
                        continue;
                    }
                    let found = plan.mentions.entry(id).or_default();
                    if !found.contains(&mention) {
                        found.push(mention);
                    }
                }
            }
        }
        if schedule_batches {
            plan.schedule(entries, scenes, opt, cancelled)?;
        }
        plan.memory = memory::History::build(&plan, entries, opt, cancelled)?;
        plan.prepare_prefixes(entries, scenes, opt, cancelled)?;
        Ok(plan)
    }

    /// Estimate the actual glossary weight once, then pack only newly
    /// referenced terms in each batch. Many short lines using different
    /// technical terms are more expensive than long stretches about one hero.
    fn schedule(
        &mut self,
        entries: &[Entry],
        scenes: &[Scene],
        opt: &Options,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(), String> {
        let available = opt.budget.saturating_sub(fixed_cost(opt));
        let costs:Vec<_>=self.terms.iter().map(|term|{
            let item=serde_json::json!({"source":term.source,"target":term.target,"kind":term.kind,"note":term.note});
            tokens(&item.to_string())+2
        }).collect();
        // Validate expanded text for every batch before any request is sent.
        let rules = opt
            .rules
            .iter()
            .any(|r| r.enabled && r.stage == "pre")
            .then(|| crate::rules::RuleSet::new(&opt.rules, &opt.terms))
            .transpose()?;
        let mut used_terms = vec![usize::MAX; costs.len()];
        let mut used = 0;
        let mut batch = Vec::new();
        let mut row_terms = Vec::new();
        for (id, &pos) in self.unique.iter().enumerate() {
            if id % 512 == 0 && cancelled() {
                return Err(CANCELLED.into());
            }
            let entry = &entries[pos];
            let mut cost = item_cost(entry, opt.review || opt.polish) + 24;
            if let Some(rules) = &rules {
                let normalized = rules.pre(entry)?;
                cost += tokens(&normalized).saturating_sub(tokens(&entry.source));
            }
            if cost > available {
                return Err(format!(
                    "第 {} 条原文或提示词过长，请调高上下文预算或缩短提示词。",
                    id + 1
                ));
            }
            row_terms.clear();
            if let Some(hits) = self.mentions.get(&id) {
                row_terms.extend(hits.iter().filter_map(|m| match m {
                    Mention::Term(i) => Some(*i),
                    _ => None,
                }));
            }
            if let Some(Mention::Term(i)) = entry.speaker.as_ref().and_then(|s| self.cast.get(s)) {
                if !row_terms.contains(i) {
                    row_terms.push(*i);
                }
            }
            let additional: usize = row_terms
                .iter()
                .filter(|&&i| used_terms[i] != self.batches.len())
                .map(|&i| costs[i])
                .sum();
            let boundary = batch.last().is_some_and(|&last: &usize| {
                let p = self.unique[last];
                let prev = &entries[p];
                if prev.kind == Kind::Character || entry.kind == Kind::Character {
                    return prev.kind != entry.kind;
                }
                scenes[pos].branch != scenes[p].branch
                    || scenes[pos].name != scenes[p].name
                    || entry.file != prev.file
            });
            // Leave room for short-term history and memory. The final wire
            // length is checked again against the actual model response.
            if !batch.is_empty()
                && (boundary
                    || batch.len() == opt.batch_size
                    || used + cost + additional > available * 3 / 4)
            {
                self.batches.push(Batch {
                    ids: std::mem::take(&mut batch),
                });
                used = 0;
            }
            for &i in &row_terms {
                if used_terms[i] != self.batches.len() {
                    used += costs[i];
                    used_terms[i] = self.batches.len();
                }
            }
            used += cost;
            batch.push(id);
        }
        if !batch.is_empty() {
            self.batches.push(Batch { ids: batch });
        }
        Ok(())
    }

    /// Automatic source excerpts with the expert's exclusions and overrides applied.
    pub fn memory_notes(&self) -> &[MemoryNote] {
        &self.memory.notes
    }

    /// Caller selects the allowed prior source and translation for a new local ID.
    /// These are suggestions only, never a translation or a memory anchor.
    pub fn set_references(&mut self, refs: HashMap<usize, (String, String)>) {
        self.references = refs;
    }

    /// Local review signals only. The desktop decides whether to request a revision.
    pub fn diagnose(&self, id: usize, entry: &Entry, target: &str) -> Vec<String> {
        let mut issues = crate::rules::diagnose_with(entry, target, self.semantic_review);
        if self.semantic_review
            && !self.ambiguous(id)
            && self.memory.changed_relationship(self, id, entry, target)
        {
            issues.push("称谓与同路线前文的亲属关系可能冲突，请核实回指".into());
        }
        issues
    }

    pub fn ambiguous(&self, id: usize) -> bool {
        self.others.contains_key(&id)
    }

    pub fn inconsistent_name(
        &self,
        id: usize,
        target: &str,
        translations: &HashMap<usize, String>,
    ) -> bool {
        self.mentions.get(&id).is_some_and(|terms| {
            terms.iter().any(|m| match *m {
                Mention::Character(other) if other != id => translations
                    .get(&other)
                    .is_some_and(|s| !s.is_empty() && !target.contains(s)),
                _ => false,
            })
        })
    }

    pub fn conflict(&self, id: usize, target: &str) -> bool {
        self.mentions.get(&id).is_some_and(|terms| {
            terms.iter().any(|m| match *m {
                Mention::Term(i) => !target.contains(&self.terms[i].target),
                Mention::Character(_) => false,
            })
        })
    }
}
