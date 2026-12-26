use super::{excerpt, fixed_cost, item_cost, prefix::glossary, tokens, Mention, Options, Plan};
use droplingo_core::{Entry, Kind};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

struct Budget(usize);

impl Budget {
    fn fits(&mut self, value: &Value) -> bool {
        let cost = tokens(&value.to_string()) + 2;
        if cost > self.0 {
            return false;
        }
        self.0 -= cost;
        true
    }
}

struct Window<'a> {
    plan: &'a Plan,
    entries: &'a [Entry],
    translated: &'a HashMap<usize, String>,
    batch: HashSet<usize>,
    compact: bool,
    fast: bool,
}

fn background(opt: &Options) -> String {
    let limit = (opt.budget / 8).min(512);
    if !opt.compact() {
        return excerpt(&opt.world, limit).to_owned();
    }
    // Deduplicate complete sentences, never individual clauses or keywords.
    let mut seen = HashSet::new();
    let mut result = String::new();
    for sentence in opt.world.split_inclusive(['。', '！', '？', '\n']) {
        if seen.insert(sentence.trim()) {
            result.push_str(sentence);
        }
    }
    excerpt(&result, limit).trim().to_owned()
}

impl Plan {
    /// IDs index `unique`, including sparse subsets after resume or local editing.
    /// Rebuild the plan after editing the glossary.
    pub fn context(
        &self,
        entries: &[Entry],
        ids: &[usize],
        opt: &Options,
        translated: &HashMap<usize, String>,
    ) -> Value {
        let window = Window {
            plan: self,
            entries,
            translated,
            batch: ids.iter().copied().collect(),
            compact: opt.compact(),
            fast: opt.mode == "fast",
        };
        let items: usize = ids
            .iter()
            .map(|&id| item_cost(&entries[self.unique[id]], opt.review || opt.polish))
            .sum();
        let mut budget = Budget(opt.budget.saturating_sub(fixed_cost(opt) + items));
        let mut result = json!({"style":opt.style,"prompt":opt.prompt,"budget":opt.budget,"mode":opt.mode,"examples":opt.examples});
        if !self.language.is_empty() {
            result["language"] = json!(self.language);
        }
        let mut routes = Vec::new();
        let mut mentions = Vec::new();
        let mut named = HashSet::new();
        // Include a branch marker for each item before spending space on
        // optional examples. Local IDs are also used for repeated source keys.
        for (local, &id) in ids.iter().enumerate() {
            let i = self.unique[id];
            let mut route = json!({"id":local, "branch":self.positions[i].branch});
            budget.fits(&route);
            if let Some(matches) = self.mentions.get(&id) {
                mentions.extend(matches);
            }
            if let Some(cast) = window.speaker(i) {
                mentions.push(cast);
                // items carry speaker on every line. A single name mapping
                // per speaker and branch suffices for the whole request.
                if !window.compact || named.insert((self.positions[i].branch, &entries[i].speaker))
                {
                    let name = json!(excerpt(window.name(cast), 64));
                    if budget.fits(&name) {
                        route["name"] = name;
                    }
                }
            }
            routes.push((i, route));
        }
        for (local, &id) in ids.iter().enumerate() {
            if let Some(others) = self.others.get(&id) {
                for &i in others {
                    let mut route = json!({"id":local, "branch":self.positions[i].branch,
                        "speaker":entries[i].speaker.as_deref().map(|v| excerpt(v,64)),
                        "kind":format!("{:?}", entries[i].kind)});
                    if budget.fits(&route) {
                        if let Some(cast) = window.speaker(i) {
                            mentions.push(cast);
                            let name = json!(excerpt(window.name(cast), 64));
                            if budget.fits(&name) {
                                route["name"] = name;
                            }
                        }
                        routes.push((i, route));
                    }
                }
            }
        }
        let mut terms = Vec::new();
        let story = routes.iter().any(|&(i, _)| window.story_row(i));
        let mask = if story && opt.budget >= 1536 && !window.fast {
            routes
                .iter()
                .map(|(i, _)| self.positions[*i].prefix.core)
                .reduce(|a, b| a & b)
                .unwrap_or(0)
        } else {
            0
        };
        let mut core = vec![None; self.core.len()];
        let mut seen = HashSet::new();
        mentions.sort_unstable_by_key(|mention| match *mention {
            Mention::Term(i) => (
                self.core
                    .iter()
                    .position(|&j| i == j)
                    .unwrap_or(self.core.len()),
                self.terms[i].source.as_str(),
            ),
            Mention::Character(_) => (self.core.len() + 1, window.name(*mention)),
        });
        for mention in mentions {
            if !seen.insert(mention) {
                continue;
            }
            let mut term = match mention {
                Mention::Term(index) => glossary(&self.terms[index]),
                Mention::Character(id) => {
                    let Some(target) = translated.get(&id) else {
                        continue;
                    };
                    json!({"source":window.name(mention),"target":target,"kind":"character"})
                }
            };
            if !budget.fits(&term) {
                term.as_object_mut().unwrap().remove("note");
                if !budget.fits(&term) {
                    continue;
                }
            }
            if let Some(k) = self
                .core
                .iter()
                .position(|&t| mention == Mention::Term(t))
                .filter(|&k| mask & (1 << k) != 0)
            {
                core[k] = Some(term);
            } else {
                terms.push(term);
            }
        }
        result["terms"] = Value::Array(terms);
        if story && !opt.world.is_empty() {
            let world = json!(background(opt));
            if budget.fits(&world) {
                result["world"] = world;
            }
        }
        // Matched names and their notes take priority. Add the rest of
        // the fixed shortlist only with room left for neighboring dialogue.
        let mut extra = Budget(budget.0 / 3);
        let reserved = extra.0;
        for (k, slot) in core.iter_mut().enumerate() {
            if mask & (1 << k) != 0 && slot.is_none() {
                let term = glossary(&self.terms[self.core[k]]);
                if extra.fits(&term) {
                    *slot = Some(term);
                }
            }
        }
        budget.0 -= reserved - extra.0;
        if core.iter().any(Option::is_some) {
            result["core"] = Value::Array(core.into_iter().flatten().collect());
        }
        let memory = story
            && opt.memory
            && !window.fast
            && opt.budget >= 1536
            && !self.memory.notes.is_empty();
        let chapter_cost = if memory {
            window.chapter(&mut budget, &mut result, &routes)
        } else {
            0
        };
        // Spend the remainder on each route's nearest neighbors first.
        let mut supplied = HashSet::new();
        for (i, route) in &mut routes {
            if !window.story_row(*i) {
                continue;
            }
            if let Some(prev) = self.positions[*i].previous {
                if !window.in_batch(prev) {
                    let mut before = window.before(*i, &mut budget, &mut supplied);
                    if let Some(chapter) = result["chapter"].as_array() {
                        before.retain(|row| {
                            !row["target"].is_null()
                                || !chapter.iter().any(|n| n["text"] == row["source"])
                        });
                    }
                    if !before.is_empty() {
                        route["before"] = Value::Array(before);
                    }
                }
            }
            let next = *i + 1;
            let preview = !window.fast
                || self.ambiguous(self.positions[*i].id)
                || entries[*i].kind == Kind::Choice
                || entries[*i].source.chars().count() <= 32;
            if preview
                && self.positions.get(next).is_some_and(|p| {
                    p.previous == Some(*i)
                        && p.branch == self.positions[*i].branch
                        && !window.in_batch(next)
                })
            {
                let after = window.sample(next, false);
                if budget.fits(&after) {
                    route["after"] = after;
                }
            }
        }
        if memory {
            window.story(&mut budget, &result, &mut routes, chapter_cost);
        }
        if !translated.is_empty() {
            if !window.fast {
                for (i, route) in &mut routes {
                    if let Some(pos) = window.voice(*i) {
                        let sample = (self.positions[*i].branch, pos);
                        if !window.compact || !supplied.contains(&sample) {
                            let voice = window.sample(pos, true);
                            if budget.fits(&voice) {
                                supplied.insert(sample);
                                route["voice"] = voice;
                            }
                        }
                    }
                }
            }
            for (i, route) in &mut routes {
                if route.get("before").is_some() {
                    let summary = window.summary(*i, &supplied);
                    if !summary.is_empty() {
                        let summary = Value::String(summary);
                        if budget.fits(&summary) {
                            route["summary"] = summary;
                        }
                    }
                }
            }
        }
        result["routes"] = Value::Array(routes.into_iter().map(|(_, route)| route).collect());
        if opt.mode == "expert" && opt.references && !self.references.is_empty() {
            let mut space = Budget(budget.0.min(opt.budget / 8).min(512));
            let mut references = Vec::new();
            for (local, id) in ids.iter().enumerate() {
                if let Some((source, target)) = self.references.get(id) {
                    let pair = json!({"id": local, "source":source, "target":target});
                    if space.fits(&pair) {
                        references.push(pair);
                    }
                }
            }
            if !references.is_empty() {
                result["references"] = Value::Array(references);
            }
        }
        result
    }
}

impl Window<'_> {
    fn story_row(&self, i: usize) -> bool {
        !self.compact
            || !matches!(self.entries[i].kind, Kind::Character | Kind::Interface)
            || self.plan.ambiguous(self.plan.positions[i].id)
    }

    fn note(&self, n: usize) -> Value {
        let note = &self.plan.memory.notes[n];
        let mut body = json!({"text":note.text});
        if let Some(s) = &self.entries[self.plan.unique[note.id]].speaker {
            body["speaker"] = json!(excerpt(s, 48));
        }
        body
    }

    /// Freeze the opening snapshot. Adding an actor, a translated line or
    /// a new revelation inside the chapter must not rewrite this prefix.
    fn chapter(&self, budget: &mut Budget, ctx: &mut Value, routes: &[(usize, Value)]) -> usize {
        let head = |i: usize| self.plan.positions[i].prefix.head();
        let Some(mut n) = routes.first().and_then(|r| head(r.0)) else {
            return 0;
        };
        if !routes.iter().all(|r| head(r.0) == Some(n)) {
            return 0;
        }
        let history = &self.plan.memory;
        let mut space = Budget((budget.0 / 5).min(160));
        let reserved = space.0;
        let mut chapter = Vec::new();
        for _ in 0..2 {
            let id = history.notes[n].id;
            if !self.batch.contains(&id) {
                let note = self.note(n);
                if space.fits(&note) {
                    chapter.push(note);
                }
            }
            let Some(older) = history.chapter_head(self.plan, self.plan.unique[id]) else {
                break;
            };
            n = older;
        }
        if !chapter.is_empty() {
            chapter.reverse();
            ctx["chapter"] = Value::Array(chapter);
        }
        let spent = reserved - space.0;
        budget.0 -= spent;
        spent
    }

    /// Newer events and actor-specific recall remain on the dynamic routes.
    fn story(
        &self,
        budget: &mut Budget,
        ctx: &Value,
        routes: &mut [(usize, Value)],
        chapter_cost: usize,
    ) {
        let history = &self.plan.memory;
        let head = |i| history.prior(self.plan, i, &self.batch);
        let Some(&(first, _)) = routes.first() else {
            return;
        };
        let common = head(first);
        // Don't bill twice for an unmodified source already present in
        // `before`. Keep an expert's correction, even for the preceding row.
        let covered: HashSet<String> = routes
            .iter()
            .filter_map(|(_, r)| r["before"].as_array())
            .flatten()
            .filter_map(|row| row["source"].as_str().map(str::to_owned))
            .chain(
                ctx["chapter"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|n| n["text"].as_str().map(str::to_owned)),
            )
            .collect();
        let mut space = Budget((budget.0 / 3).min(480 - chapter_cost));
        let reserved = space.0;
        let mut add = |dst: &mut Value, at: usize, ids: &[usize]| {
            let mut selected = Vec::new();
            for n in history.recall(at, self.plan, self.entries, &self.batch, ids, self.compact) {
                let note = &history.notes[n];
                if covered.contains(&note.text) {
                    continue;
                }
                let excerpted = self.note(n);
                if space.fits(&excerpted) {
                    selected.push(excerpted);
                }
            }
            if !selected.is_empty() {
                *dst = Value::Array(selected);
            }
        };
        if routes.iter().all(|(i, _)| head(*i) == common) {
            if let Some(h) = common {
                let ids: Vec<_> = routes.iter().map(|(i, _)| *i).collect();
                let mut notes = Value::Null;
                add(&mut notes, h, &ids);
                if !notes.is_null() {
                    routes[0].1["memory"] = notes;
                }
            }
        } else {
            for (i, route) in routes {
                if let Some(h) = head(*i).filter(|_| self.story_row(*i)) {
                    let mut notes = Value::Null;
                    add(&mut notes, h, &[*i]);
                    if !notes.is_null() {
                        route["memory"] = notes;
                    }
                }
            }
        }
        budget.0 -= reserved - space.0;
    }

    fn speaker(&self, i: usize) -> Option<Mention> {
        self.plan
            .cast
            .get(self.entries[i].speaker.as_ref()?)
            .copied()
    }

    fn name(&self, mention: Mention) -> &str {
        match mention {
            Mention::Character(id) => &self.entries[self.plan.unique[id]].source,
            Mention::Term(index) => &self.plan.terms[index].source,
        }
    }

    fn in_batch(&self, i: usize) -> bool {
        self.batch.contains(&self.plan.positions[i].id)
    }

    fn sample(&self, i: usize, with_translation: bool) -> Value {
        let mut data = json!({"source":excerpt(&self.entries[i].source,120)});
        if let Some(speaker) = &self.entries[i].speaker {
            data["speaker"] = json!(excerpt(speaker, 48));
        }
        if with_translation {
            if let Some(target) = self.translated.get(&self.plan.positions[i].id) {
                data["target"] = json!(excerpt(target, 120));
            }
        }
        data
    }

    fn before(
        &self,
        start: usize,
        budget: &mut Budget,
        supplied: &mut HashSet<(usize, usize)>,
    ) -> Vec<Value> {
        let mut before = Vec::new();
        let mut pos = self.plan.positions[start].previous;
        let mut seen = [usize::MAX; 3];
        let steps = if self.fast { 2 } else { 3 };
        for step in 0..steps {
            let Some(i) = pos else { break };
            if self.in_batch(i) || seen[..step].contains(&i) {
                break;
            }
            seen[step] = i;
            let sample = self.sample(i, true);
            if !budget.fits(&sample) {
                break;
            }
            if self.compact && sample.get("target").is_some() {
                supplied.insert((self.plan.positions[start].branch, i));
            }
            before.push(sample);
            pos = self.plan.positions[i].previous;
        }
        before.reverse();
        before
    }

    /// Echo the most recent translated line by this speaker, within the
    /// known path only. Skip the three immediate neighbors already supplied.
    fn voice(&self, start: usize) -> Option<usize> {
        let speaker = self.entries[start].speaker.as_ref()?;
        if self.entries[start].kind != droplingo_core::Kind::Dialogue {
            return None;
        }
        let mut seen = HashSet::from([start]);
        let mut i = start;
        for distance in 1..=128 {
            i = self.plan.positions[i].previous?;
            if !seen.insert(i) {
                break;
            }
            let line = &self.entries[i];
            let id = self.plan.positions[i].id;
            if line.kind != droplingo_core::Kind::Dialogue
                || line.speaker.as_ref() != Some(speaker)
                || self.in_batch(i)
                || self.plan.ambiguous(id)
                || !self.translated.contains_key(&id)
            {
                continue;
            }
            return (distance > 3).then_some(i);
        }
        None
    }

    /// Extract a short, deterministic recap from successively wider windows.
    /// Follow only unambiguous predecessor links, including across static jumps.
    fn summary(&self, start: usize, supplied: &HashSet<(usize, usize)>) -> String {
        let mut seen = HashSet::from([start]);
        let mut pos = self.plan.positions[start].previous;
        let mut highlights = Vec::new();
        let mut threshold = 4;
        for distance in 1..=128 {
            let Some(i) = pos else { break };
            if !seen.insert(i) || self.in_batch(i) {
                break;
            }
            let row = &self.plan.positions[i];
            if distance >= threshold
                && (!self.compact || !supplied.contains(&(self.plan.positions[start].branch, i)))
            {
                if let Some(target) = self.translated.get(&row.id) {
                    highlights.push(excerpt(target, 56));
                    if self.fast {
                        break;
                    }
                    threshold = distance * 3;
                }
            }
            pos = row.previous;
        }
        highlights.reverse();
        highlights.join(" … ")
    }
}
