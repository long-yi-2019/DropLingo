//! Extractive memory. Preserve complete source assertions, questions and
//! negations instead of inferring facts from an isolated keyword. Anchors use
//! local IDs only. Retrieval follows the proven predecessor graph, not the
//! position in the script or the order in which requests completed.
use super::{MemoryNote, Mention, Options, Plan, Position};
use aho_corasick::{AhoCorasick, MatchKind};
use droplingo_core::{Entry, Kind, CANCELLED};
use std::collections::{HashMap, HashSet};

const LIMIT: usize = 2048;
const NONE: u16 = u16::MAX;
const EDITED: u8 = 4;
const RELATION: u8 = 3;
const EVENT: u8 = 2;
const LANDMARK: u8 = 1;

#[derive(Default, Debug)]
pub(super) struct History {
    pub(super) notes: Vec<MemoryNote>,
    salience: Vec<u8>,
    actors: Vec<Vec<String>>,
    speakers: Vec<Option<String>>,
    // One index per occurrence, including duplicates, so a shared translation
    // cannot give two routes the same past. Each note points to the preceding
    // note through the same array. No per-line history clones.
    head: Vec<u16>,
}

impl History {
    pub(super) fn build(
        plan: &Plan,
        entries: &[Entry],
        opt: &Options,
        stop: &dyn Fn() -> bool,
    ) -> Result<Self, String> {
        let mut edits = HashMap::new();
        if opt.memory_notes.len() > 512 {
            return Err("记忆修订最多 512 条。".into());
        }
        for note in &opt.memory_notes {
            if note.id >= plan.unique.len()
                || note.text.chars().count() > 256
                || note.text.contains(char::is_control)
                || edits.insert(note.id, note.text.trim()).is_some()
            {
                return Err("记忆修订须对应不同的原文，单条限 256 字且不能含控制字符。".into());
            }
        }
        if opt.mode == "fast" || !opt.memory {
            return Ok(Self::default());
        }
        let mut repeated = vec![false; plan.unique.len()];
        for (i, p) in plan.positions.iter().enumerate() {
            if i != plan.unique[p.id] {
                repeated[p.id] = true;
            }
        }
        let cues = Cues::new();
        // Reserve a share for each part of a very long story. A dense opening
        // must not consume the allowance of the last chapter. Fill free slots
        // with salient events, preferring explicit relationships.
        let capacity = LIMIT - edits.len();
        let segment = plan.unique.len().div_ceil(capacity / 2).max(128);
        let mut selected = Vec::new();
        let mut extra = Vec::new();
        for (part, chunk) in plan.unique.chunks(segment).enumerate() {
            let mut best = [None; 2];
            for (k, &i) in chunk.iter().enumerate() {
                let id = part * segment + k;
                if id.is_multiple_of(512) && stop() {
                    return Err(CANCELLED.into());
                }
                let e = &entries[i];
                let allowed = !repeated[id] && matches!(e.kind, Kind::Dialogue | Kind::Narration);
                if let Some(text) = edits.get(&id) {
                    if !allowed {
                        return Err("记忆锚点须为仅出现一次的对白或旁白。".into());
                    }
                    if !text.is_empty() {
                        selected.push((id, EDITED));
                    }
                    continue;
                }
                if !allowed {
                    continue;
                }
                let rank = cues.rank(e);
                if rank == 0 {
                    continue;
                }
                let slot = &mut best[usize::from(rank == RELATION)];
                if slot.is_none_or(|(_, previous)| rank > previous) {
                    if let Some((index, score)) = slot.replace((id, rank)) {
                        if score >= EVENT {
                            extra.push((index, score));
                        }
                    }
                } else if rank >= EVENT {
                    extra.push((id, rank));
                }
            }
            selected.extend(best.into_iter().flatten());
        }
        extra.sort_unstable_by_key(|&(id, rank)| (std::cmp::Reverse(rank), id));
        selected.extend(extra.into_iter().take(LIMIT.saturating_sub(selected.len())));
        selected.sort_unstable();
        let mut history = Self::default();
        if selected.is_empty() {
            return Ok(history);
        }
        let mut by_position = vec![NONE; entries.len()];
        for (id, rank) in selected {
            let pos = plan.unique[id];
            let e = &entries[pos];
            let text = edits
                .get(&id)
                .copied()
                .unwrap_or(e.source.trim())
                .to_owned();
            by_position[pos] = history.notes.len() as u16;
            history.actors.push(actors(e, plan, entries));
            history.speakers.push(e.speaker.clone());
            history.notes.push(MemoryNote { id, text });
            history.salience.push(rank);
        }
        history.head = predecessor_heads(&plan.positions, &by_position, stop)?;
        Ok(history)
    }

    /// A role added to a name can contradict an earlier explicit statement.
    /// Require the same narrator or speaker and a named subject. Do not infer
    /// identities from pronouns, route labels or a character's apparent gender.
    pub(super) fn changed_relationship(
        &self,
        plan: &Plan,
        id: usize,
        entry: &Entry,
        target: &str,
    ) -> bool {
        let Some(mut cursor) = plan.unique.get(id).and_then(|&i| self.head.get(i)).copied() else {
            return false;
        };
        let src = entry.source.trim();
        if !matches!(entry.kind, Kind::Narration | Kind::Dialogue)
            || src.contains(['[', '{', '姉', '妹', '兄', '弟'])
            || target.contains(['[', '{'])
            || src.contains("sister")
            || src.contains("brother")
        {
            return false;
        }
        let pairs = [
            ("older sister", "姉", "姐姐"),
            ("younger sister", "妹", "妹妹"),
            ("older brother", "兄", "哥哥"),
            ("younger brother", "弟", "弟弟"),
        ];
        let Some((_, _, actual)) = pairs
            .iter()
            .find(|(_, _, role)| target.trim_start().starts_with(role))
        else {
            return false;
        };
        while cursor != NONE {
            let n = usize::from(cursor);
            let note = &self.notes[n];
            cursor = self.head[plan.unique[note.id]];
            if self.salience[n] != RELATION || self.speakers[n] != entry.speaker {
                continue;
            }
            let statement = note.text.split(['.', '。']).next().unwrap_or_default();
            let (name, role) = if let Some((name, role)) = statement.split_once(" is my ") {
                (name, role)
            } else if let Some((name, role)) = statement.split_once("は私の") {
                (name, role.trim_end_matches("です").trim_end_matches('だ'))
            } else {
                continue;
            };
            if name.is_empty()
                || !name.chars().all(char::is_alphabetic)
                || matches!(name, "He" | "She" | "This" | "That" | "彼" | "彼女")
                || !src
                    .strip_prefix(name)
                    .is_some_and(|s| s.starts_with([' ', 'は', 'が']))
            {
                continue;
            }
            if let Some((_, _, expected)) =
                pairs.iter().find(|(en, ja, _)| role == *en || role == *ja)
            {
                return expected != actual;
            }
        }
        false
    }

    /// Prefixes carry a small number of explicit events and relationships.
    /// Don't fill them with generic landmarks from very distant scenes.
    pub(super) fn chapter_head(&self, plan: &Plan, i: usize) -> Option<usize> {
        let mut n = *self.head.get(i)?;
        for _ in 0..8 {
            if n == NONE {
                break;
            }
            let index = usize::from(n);
            if self.salience[index] >= EVENT {
                return Some(index);
            }
            n = self.head[plan.unique[self.notes[index].id]];
        }
        None
    }

    pub(super) fn prior(&self, plan: &Plan, i: usize, batch: &HashSet<usize>) -> Option<usize> {
        let mut n = *self.head.get(i)?;
        while n != NONE {
            let note = &self.notes[n as usize];
            if !batch.contains(&note.id) {
                return Some(n as usize);
            }
            n = self.head[plan.unique[note.id]];
        }
        None
    }

    /// Keep the most recent past anchors stable. Retrieve at most two
    /// additional earlier pieces of evidence about the active characters.
    /// An explicit edit outranks a heuristic match. Ties favor newer facts.
    pub(super) fn recall(
        &self,
        start: usize,
        plan: &Plan,
        entries: &[Entry],
        batch: &HashSet<usize>,
        focus: &[usize],
        compact: bool,
    ) -> Vec<usize> {
        let mut recent = Vec::new();
        let mut related = Vec::new();
        let names: HashSet<_> = focus
            .iter()
            .flat_map(|&i| actors(&entries[i], plan, entries))
            .collect();
        let mut cursor = Some(start);
        let recent_limit = if compact { 1 } else { 2 };
        while let Some(n) = cursor {
            let id = self.notes[n].id;
            cursor = self.prior(plan, plan.unique[id], batch);
            let rank = self.salience[n];
            let shared = self.actors[n].iter().any(|name| names.contains(name));
            if compact && rank < EVENT && !shared {
                continue;
            }
            if recent.len() < recent_limit {
                recent.push(n);
                continue;
            }
            if rank == EDITED || shared && (compact || rank >= EVENT) {
                let priority = (rank == EDITED, shared, rank);
                let insert = related.partition_point(|&(p, _)| p >= priority);
                if insert < 2 {
                    related.insert(insert, (priority, n));
                    related.truncate(2);
                }
            }
        }
        recent.extend(related.into_iter().map(|(_, n)| n));
        recent
    }
}

// Resolve the functional predecessor graph in O(entries), including forward
// jumps into files that happened to sort earlier. A cycle has no unique
// starting state. Exclude all its members from long-term history.
fn predecessor_heads(
    positions: &[Position],
    notes: &[u16],
    stop: &dyn Fn() -> bool,
) -> Result<Vec<u16>, String> {
    const NEW: u16 = NONE - 1;
    const ACTIVE: u16 = NONE - 2;
    const CYCLE: u16 = NONE - 3;
    let mut head = vec![NEW; positions.len()];
    let mut path = Vec::new();
    for start in 0..positions.len() {
        if head[start] != NEW {
            continue;
        }
        let mut i = Some(start);
        let mut latest = loop {
            let Some(pos) = i else { break NONE };
            match head[pos] {
                NEW => {
                    if path.len().is_multiple_of(1024) && stop() {
                        return Err(CANCELLED.into());
                    }
                    path.push(pos);
                    head[pos] = ACTIVE;
                    i = positions[pos].previous;
                }
                ACTIVE => {
                    while let Some(node) = path.pop() {
                        head[node] = CYCLE;
                        if node == pos {
                            break;
                        }
                    }
                    break NONE;
                }
                CYCLE => break NONE,
                previous => {
                    break if notes[pos] != NONE {
                        notes[pos]
                    } else {
                        previous
                    }
                }
            }
        };
        while let Some(node) = path.pop() {
            head[node] = latest;
            if notes[node] != NONE {
                latest = notes[node]
            }
        }
    }
    for item in &mut head {
        if *item == CYCLE {
            *item = NONE;
        }
    }
    Ok(head)
}

// Speaker IDs, capitalized names and Japanese subjects serve as lookup keys
// only. They never turn into inferred identities in the model prompt.
fn actors(e: &Entry, plan: &Plan, entries: &[Entry]) -> Vec<String> {
    let mut names = Vec::new();
    if let Some(s) = e.speaker.as_deref().filter(|s| !s.is_empty()) {
        names.push(s.to_ascii_lowercase());
        // Ren'Py scripts often use a short speaker ID such as 'm'. Match
        // its declared display name against earlier narrative mentions.
        if let Some(cast) = plan.cast.get(s) {
            let display = match *cast {
                Mention::Term(i) => &plan.terms[i].source,
                Mention::Character(i) => &entries[plan.unique[i]].source,
            };
            names.extend(
                display
                    .split_whitespace()
                    .take(3)
                    .map(str::to_ascii_lowercase),
            );
        }
    }
    for word in e.source.split(|c: char| !c.is_ascii_alphabetic()) {
        if names.len() >= 10 {
            break;
        }
        if (2..=40).contains(&word.len())
            && word.as_bytes()[0].is_ascii_uppercase()
            && !matches!(
                word,
                "The"
                    | "You"
                    | "He"
                    | "She"
                    | "They"
                    | "It"
                    | "But"
                    | "What"
                    | "My"
                    | "We"
                    | "This"
                    | "That"
                    | "And"
            )
        {
            names.push(word.to_ascii_lowercase());
        }
    }
    for word in e
        .source
        .split(|c: char| !matches!(c,'\u{3400}'..='\u{9fff}'|'\u{30a1}'..='\u{30ff}'))
    {
        if names.len() >= 10 {
            break;
        }
        if (2..=10).contains(&word.chars().count()) {
            names.push(word.to_owned());
        }
    }
    names
}

struct Cues {
    matcher: AhoCorasick,
    relation_count: usize,
}

impl Cues {
    fn new() -> Self {
        const RELATIONS: &[&str] = &[
            "sister",
            "brother",
            "mother",
            "father",
            "daughter",
            "son",
            "parent",
            "parents",
            "twin",
            "cousin",
            "aunt",
            "uncle",
            "guardian",
            "partner",
            "girlfriend",
            "boyfriend",
            "husband",
            "wife",
            "fiancé",
            "fiancée",
            "married",
            "teacher",
            "mentor",
            "disciple",
            "master",
            "real name",
            "true identity",
            "childhood friend",
            "call me",
            "best friend",
            "captain",
            "heir",
            "姉",
            "兄",
            "妹",
            "弟",
            "母",
            "父",
            "娘",
            "息子",
            "家族",
            "親友",
            "幼なじみ",
            "幼馴染",
            "婚約",
            "夫婦",
            "恋人",
            "師匠",
            "先輩",
            "正体",
            "本名",
            "相棒",
            "呼んで",
        ];
        const EVENTS: &[&str] = &[
            "promised",
            "vowed",
            "betrayed",
            "secret",
            "murdered",
            "killed",
            "died",
            "disappeared",
            "stolen",
            "confessed",
            "escaped",
            "was born",
            "was taken",
            "left behind",
            "gave me",
            "password",
            "remember",
            "swore",
            "lost",
            "forgotten",
            "revealed",
            "belongs to",
            "約束",
            "誓っ",
            "裏切",
            "秘密",
            "亡くな",
            "死ん",
            "殺し",
            "消えた",
            "生まれ",
            "盗ま",
            "告白",
            "合言葉",
            "渡した",
            "忘れ",
            "覚えて",
        ];
        Self {
            matcher: AhoCorasick::builder()
                .ascii_case_insensitive(true)
                // Check word boundaries after choosing parents over parent.
                .match_kind(MatchKind::LeftmostLongest)
                .build(RELATIONS.iter().chain(EVENTS))
                .expect("fixed story cues"),
            relation_count: RELATIONS.len(),
        }
    }

    fn rank(&self, e: &Entry) -> u8 {
        let s = e.source.trim();
        // Avoid cut-off prose and cues from inside control sequences. Raw
        // script commands are not useful as speaker/relationship evidence.
        if s.len() > 768
            || s.chars().count() > 240
            || s.contains(char::is_control)
            || s.contains(['[', '{', '\\', '%'])
        {
            return 0;
        }
        let mut rank = 0;
        for m in self.matcher.find_iter(s) {
            let hit = &s[m.start()..m.end()];
            // English cues include accented endings (fiancé, fiancée).
            if hit.starts_with(|c: char| c.is_ascii_alphabetic())
                && (s[..m.start()].ends_with(|c: char| c.is_ascii_alphabetic())
                    || s[m.end()..].starts_with(|c: char| c.is_ascii_alphabetic()))
            {
                continue;
            }
            rank = rank.max(if m.pattern().as_usize() < self.relation_count {
                RELATION
            } else {
                EVENT
            });
        }
        let letters = s.chars().filter(|c| c.is_alphabetic()).take(14).count();
        if letters < 4 || (s.is_ascii() && s.split_whitespace().count() < 3) {
            return 0;
        }
        if rank == 0
            && e.kind == Kind::Narration
            && letters >= 14
            && s.ends_with(['.', '!', '。', '！'])
        {
            rank = LANDMARK;
        }
        rank
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relationship_cues_match_the_longest_whole_word() {
        let cues = Cues::new();
        let rank = |source: &str| {
            cues.rank(&Entry {
                source: source.into(),
                file: String::new(),
                line: 1,
                speaker: None,
                kind: Kind::Dialogue,
            })
        };
        for sentence in [
            "They are my parents.",
            "I am her parent.",
            "She is my fiancée.",
            "He is my fiancé.",
            "彼は私の兄です。",
        ] {
            assert_eq!(rank(sentence), RELATION, "{sentence}");
        }
        for sentence in [
            "The glass is transparent.",
            "They are my grandparents.",
            "They discussed fiancéehood.",
        ] {
            assert_eq!(rank(sentence), 0, "{sentence}");
        }
    }
}
