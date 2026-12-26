use super::{plain, Changes, Term};
use aho_corasick::{AhoCorasick, Match, MatchKind};
use std::collections::{HashMap, HashSet};

#[derive(Debug)]
pub(super) struct Aliases {
    sources: AhoCorasick,
    spellings: AhoCorasick,
    owners: Vec<Option<usize>>,
    preferred: Vec<String>,
}

// Match Ann in "Annさん" but not in "Anna" or "Ann_2".
fn whole(text: &str, m: Match) -> bool {
    let word = |b: &u8| b.is_ascii_alphanumeric() || *b == b'_';
    let bytes = text.as_bytes();
    !(word(&bytes[m.start()]) && bytes[..m.start()].last().is_some_and(word)
        || word(&bytes[m.end() - 1]) && bytes[m.end()..].first().is_some_and(word))
}

impl Aliases {
    pub(super) fn new(terms: &[Term]) -> Result<Option<Self>, String> {
        if terms.iter().all(|t| t.alternatives.is_empty()) {
            return Ok(None);
        }
        let mut names = HashMap::new();
        for (id, term) in terms.iter().enumerate() {
            if term.source.trim().is_empty() || term.target.trim().is_empty() {
                return Err("请补全术语原文和译名。".into());
            }
            // Index preferred spellings too. A shared alias or an alias
            // embedded in another known full name must not be rewritten.
            for name in std::iter::once(&term.target).chain(&term.alternatives) {
                if !name.trim().is_empty() && plain(name) {
                    let owner = names.entry(name).or_insert(Some(id));
                    if *owner != Some(id) {
                        *owner = None;
                    }
                }
            }
        }
        let (names, owners): (Vec<_>, Vec<_>) = names.into_iter().unzip();
        let mut builder = AhoCorasick::builder();
        builder.match_kind(MatchKind::LeftmostLongest);
        let error = |_| "术语别名过多，无法建立索引。";
        Ok(Some(Self {
            sources: builder
                .build(terms.iter().map(|t| &t.source))
                .map_err(error)?,
            spellings: builder.build(names).map_err(error)?,
            owners,
            preferred: terms.iter().map(|t| t.target.clone()).collect(),
        }))
    }

    pub(super) fn collect<'a>(&'a self, source: &str, target: &str, changes: &mut Changes<'a>) {
        let mentioned: HashSet<_> = self
            .sources
            .find_iter(source)
            .filter(|&hit| whole(source, hit))
            .map(|hit| hit.pattern().as_usize())
            .collect();
        if mentioned.is_empty() {
            return;
        }
        let mut candidates = HashMap::new();
        for hit in self.spellings.find_iter(target) {
            let Some(owner) = self.owners[hit.pattern().as_usize()] else {
                continue;
            };
            if mentioned.contains(&owner) && whole(target, hit) {
                candidates
                    .entry(owner)
                    .and_modify(|m| *m = None)
                    .or_insert(Some(hit));
            }
        }
        for (owner, hit) in candidates {
            let Some(hit) = hit else { continue };
            let found = &target[hit.range()];
            let wanted = &self.preferred[owner];
            if found != wanted
                && plain(wanted)
                && (found.chars().count() >= 2 || found == target.trim())
            {
                changes.entry(hit.start()).or_insert((hit.end(), wanted));
            }
        }
    }
}
