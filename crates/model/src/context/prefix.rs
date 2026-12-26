//! Cache groups are hints for scheduling, never a source of story evidence.
//! Each occurrence owns the prefix of its known route, including duplicates.
use super::{tokens, Mention, Options, Plan, Term};
use droplingo_core::{Entry, Scene, CANCELLED};
use serde_json::{json, Value};

#[derive(Debug, Default, Clone, Copy)]
pub(super) struct Prefix {
    pub(super) core: u8,
    // 0 means this chapter has no preceding evidence.
    chapter: u16,
}

impl Prefix {
    pub(super) fn head(self) -> Option<usize> {
        usize::from(self.chapter).checked_sub(1)
    }
}

pub(super) fn glossary(term: &Term) -> Value {
    let mut value = json!({"source":term.source,"target":term.target});
    if !term.kind.is_empty() {
        value["kind"] = json!(term.kind);
    }
    if !term.note.is_empty() {
        value["note"] = json!(term.note);
    }
    value
}

impl Plan {
    /// Stable for a task. Equal nonzero values identify the same shortlist
    /// of approved names and opening memory, independent of worker order.
    pub fn prefix_group(&self, id: usize) -> usize {
        let p = self.positions[self.unique[id]].prefix;
        usize::from(p.chapter) << 8 | usize::from(p.core)
    }

    fn references(&self, entries: &[Entry], i: usize) -> impl Iterator<Item = usize> + '_ {
        let hits = self.mentions.get(&self.positions[i].id);
        let cast = entries[i].speaker.as_ref().and_then(|s| self.cast.get(s));
        hits.into_iter()
            .flatten()
            .chain(cast.filter(|c| !hits.is_some_and(|h| h.contains(c))))
            .filter_map(|m| match *m {
                Mention::Term(t) => Some(t),
                _ => None,
            })
    }

    pub(super) fn prepare_prefixes(
        &mut self,
        entries: &[Entry],
        scenes: &[Scene],
        opt: &Options,
        stop: &dyn Fn() -> bool,
    ) -> Result<(), String> {
        if opt.budget < 1536 || opt.mode == "fast" {
            return Ok(());
        }
        if !self.terms.is_empty() {
            let mut counts = vec![0usize; self.terms.len()];
            for (id, &pos) in self.unique.iter().enumerate() {
                if id.is_multiple_of(512) && stop() {
                    return Err(CANCELLED.into());
                }
                for t in self.references(entries, pos) {
                    counts[t] += 1;
                }
            }
            let mut ids: Vec<_> = (0..counts.len()).filter(|&i| counts[i] >= 3).collect();
            ids.sort_unstable_by_key(|&i| (std::cmp::Reverse(counts[i]), &self.terms[i].source));
            let mut remaining = (opt.budget / 20).min(192);
            for t in ids {
                let cost = tokens(&glossary(&self.terms[t]).to_string()) + 2;
                if cost <= remaining.min(80) {
                    self.core.push(t);
                    remaining -= cost;
                    if self.core.len() == 8 {
                        break;
                    }
                }
            }
        }
        if self.core.is_empty() && self.memory.notes.is_empty() {
            return Ok(());
        }
        // Do not skip disconnected entries even if the file and label match.
        // Bound the age of a snapshot in a single very long label.
        let mut start = 0;
        while start < entries.len() {
            if stop() {
                return Err(CANCELLED.into());
            }
            let mut end = start + 1;
            while end < entries.len()
                && end - start < 128
                && self.positions[end].previous == Some(end - 1)
                && scenes[end].branch == scenes[start].branch
                && scenes[end].name == scenes[start].name
                && entries[end].file == entries[start].file
            {
                end += 1;
            }
            let mut prefix = Prefix::default();
            if opt.memory {
                if let Some(n) = self.memory.chapter_head(self, start) {
                    prefix.chapter = (n + 1) as u16;
                }
            }
            // Restrict the project shortlist to this route. An exclusive
            // character on another branch must not enter the shared prefix.
            if !self.core.is_empty() {
                let mut seen = 0u8;
                for i in start..end {
                    for t in self.references(entries, i) {
                        if let Some(bit) = self.core.iter().position(|&k| k == t) {
                            // A single local occurrence earns a dynamic entry
                            // in its own request, not a slot in every batch.
                            let mask = 1 << bit;
                            if !opt.compact() || seen & mask != 0 {
                                prefix.core |= mask;
                            }
                            seen |= mask;
                        }
                    }
                }
            }
            for pos in &mut self.positions[start..end] {
                pos.prefix = prefix;
            }
            start = end;
        }
        Ok(())
    }
}
