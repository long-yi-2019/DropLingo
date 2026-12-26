use super::*;
use crate::{Entry, Kind, Scene};

#[derive(Clone)]
struct Candidate {
    conditions: paths::Conditions,
    text: String,
    loc: Loc,
    path: Vec<String>,
    kind: &'static str,
}
#[derive(Default)]
struct Values {
    items: Vec<Candidate>,
    partial: bool,
    template: Option<Candidate>,
}

struct Walker<'a> {
    conditions: paths::Conditions,
    program: &'a Program,
    stack: Vec<Id>,
    steps: usize,
    remaining: usize,
    truncated: bool,
    path: Vec<String>,
}

impl Walker<'_> {
    // Bind predicate variables through the same call frames as returned
    // strings. A copied name shares its source; rebinding creates a new ID.
    fn assume(&mut self, mut fact: paths::Fact, mut bindings: &[Id]) -> Result<bool, ()> {
        let p = self.program;
        for _ in 0..MAX_DEPTH {
            if !self.spend() {
                return Err(());
            }
            let id = fact.symbol;
            if let (paths::Test::Truth, Some(&b)) = (&fact.test, p.paths.constants.get(&id)) {
                return Ok(b == fact.positive);
            }
            match p.values.get(id) {
                Some(Value::Name(_, v)) if *v != UNKNOWN => fact.symbol = *v,
                Some(Value::Parameter(name, idx)) if !bindings.is_empty() => {
                    let (&call, rest) = bindings.split_last().unwrap();
                    if !matches!(&p.values[call],Value::Call(n,_) if n==name) {
                        break;
                    }
                    let Some((param, default)) =
                        p.functions.get(name).and_then(|f| f.params.get(*idx))
                    else {
                        break;
                    };
                    let arg = self.arg(call, *idx, param, *default);
                    if arg == UNKNOWN {
                        break;
                    }
                    fact.symbol = arg;
                    bindings = rest;
                }
                Some(Value::Text(s, _)) => {
                    let b = match &fact.test {
                        paths::Test::Truth => !s.is_empty(),
                        paths::Test::Equals(v) => v.as_ref() == s,
                        paths::Test::Invocation(_) | paths::Test::PositiveNumber => break,
                    };
                    return Ok(b == fact.positive);
                }
                _ => break,
            }
        }
        self.conditions.add(fact)
    }
    fn feasible(
        &mut self,
        facts: impl Iterator<Item = paths::Fact>,
        bindings: &[Id],
        out: &mut Values,
    ) -> bool {
        for fact in facts {
            match self.assume(fact, bindings) {
                Ok(true) => (),
                Ok(false) => return false,
                Err(()) => {
                    self.truncated = true;
                    out.partial = true;
                    return false;
                }
            }
        }
        true
    }
    fn charge(&mut self, n: usize) -> bool {
        if MAX_STEPS - self.steps < n || self.remaining < n {
            self.remaining = 0;
            self.truncated = true;
            return false;
        }
        self.steps += n;
        self.remaining -= n;
        true
    }
    fn spend(&mut self) -> bool {
        self.charge(1)
    }
    fn arg(&mut self, call: Id, idx: usize, param: &str, default: Id) -> Id {
        let Value::Call(_, args) = &self.program.values[call] else {
            return UNKNOWN;
        };
        if !self.charge(args.len()) {
            return UNKNOWN;
        }
        args.iter()
            .enumerate()
            .find(|(j, (k, _))| match k {
                Some(k) => k == param,
                None => *j == idx,
            })
            .map_or(default, |(_, a)| a.1)
    }
    fn walk(&mut self, id: Id, keys: &[Key], bindings: &[Id], out: &mut Values) {
        if !self.spend() || id == UNKNOWN || self.stack.contains(&id) {
            out.partial = true;
            return;
        }
        if self.stack.len() >= MAX_DEPTH || out.items.len() >= MAX_FAN {
            self.truncated = true;
            out.partial = true;
            return;
        }
        self.stack.push(id);
        let len = self.path.len();
        if let Some(guards) = self.program.paths.nodes.get(&id) {
            let saved = self.conditions.clone();
            if self.feasible(guards.iter().cloned(), bindings, out) {
                self.visit(id, keys, bindings, out);
            }
            self.conditions = saved;
        } else {
            self.visit(id, keys, bindings, out);
        }
        self.path.truncate(len);
        self.stack.pop();
    }
    fn union(&mut self, ids: &[Id], keys: &[Key], bindings: &[Id], out: &mut Values) {
        if ids.len() > MAX_FAN {
            self.truncated = true;
            out.partial = true;
        }
        for &id in ids.iter().take(MAX_FAN) {
            if self.steps >= MAX_STEPS || self.remaining == 0 || out.items.len() >= MAX_FAN {
                out.partial = true;
                self.truncated = true;
                break;
            }
            self.walk(id, keys, bindings, out);
        }
    }
    fn visit(&mut self, id: Id, keys: &[Key], bindings: &[Id], out: &mut Values) {
        let p = self.program;
        let v = &p.values[id];
        match v {
            Value::Text(s, loc) | Value::Pattern(s, loc) if keys.is_empty() => {
                if s.is_empty()
                    && !self
                        .stack
                        .iter()
                        .any(|&n| matches!(p.values[n], Value::Concat(_)))
                {
                    return;
                }
                let mut path = self
                    .path
                    .iter()
                    .rev()
                    .take(MAX_PATH)
                    .cloned()
                    .collect::<Vec<_>>();
                if path.len() == MAX_PATH {
                    path[MAX_PATH - 1] = "显示".into();
                }
                let kind = if path.iter().any(|s| s.starts_with('[')) {
                    "容器"
                } else if path
                    .iter()
                    .any(|s| s.starts_with("renpy.") || s.contains('(') && !s.starts_with("text "))
                {
                    "调用"
                } else {
                    "变量"
                };
                if matches!(v, Value::Pattern(..)) {
                    out.partial = true;
                    out.template.get_or_insert_with(|| Candidate {
                        conditions: self.conditions.clone(),
                        text: s.clone(),
                        loc: loc.clone(),
                        path,
                        kind: "待确认模板",
                    });
                } else {
                    path.dedup();
                    out.items.push(Candidate {
                        conditions: self.conditions.clone(),
                        text: s.clone(),
                        loc: loc.clone(),
                        path,
                        kind,
                    });
                }
            }
            Value::Global(name) => {
                self.path.push(name.clone());
                if let Some(ids) = p.globals.get(name) {
                    self.union(ids, keys, bindings, out)
                } else {
                    out.partial = true
                }
            }
            Value::Name(name, base) => {
                self.path.push(name.clone());
                self.walk(*base, keys, bindings, out);
            }
            Value::Phi(ids) => {
                if let Some(tests) = p.paths.joins.get(&id) {
                    for (i, &value) in ids.iter().enumerate() {
                        let saved = self.conditions.clone();
                        if self.feasible(paths::arm(tests, i), bindings, out) {
                            self.walk(value, keys, bindings, out);
                        }
                        self.conditions = saved;
                    }
                } else {
                    self.union(ids, keys, bindings, out)
                }
            }
            Value::Read(base, key) => {
                self.path.push(match key {
                    Key::Field(k) => format!("[{}]", k.chars().take(80).collect::<String>()),
                    Key::At(i) => format!("[{i}]"),
                    Key::FromEnd(i) => format!("[-{i}]"),
                    Key::Each => "[*]".into(),
                    Key::Keys => "[keys]".into(),
                    Key::Values => "[values]".into(),
                });
                let mut next = keys.to_vec();
                next.push(key.clone());
                self.walk(*base, &next, bindings, out);
            }
            Value::AppendedRow(index, field, item) => {
                if let [rest @ .., Key::At(0) | Key::Each, Key::Field(k), selection] = keys {
                    if k == field && (*selection == Key::At(*index) || *selection == Key::Each) {
                        self.walk(*item, rest, bindings, out);
                    }
                }
            }
            Value::Items(ids) => match keys.split_last() {
                Some((Key::Each, rest)) => self.union(ids, rest, bindings, out),
                Some((Key::FromEnd(i), rest)) => self.walk(
                    ids.len()
                        .checked_sub(*i)
                        .and_then(|idx| ids.get(idx))
                        .copied()
                        .unwrap_or(UNKNOWN),
                    rest,
                    bindings,
                    out,
                ),
                Some((Key::At(i), rest)) => {
                    self.walk(ids.get(*i).copied().unwrap_or(UNKNOWN), rest, bindings, out)
                }
                _ => out.partial = true,
            },
            Value::Fields(fields) => match keys.split_last() {
                Some((Key::Field(k), rest)) => {
                    if !self.charge(fields.len()) {
                        out.partial = true;
                        return;
                    }
                    let id = fields
                        .iter()
                        .rev()
                        .find(|(name, _, _)| name == k)
                        .map_or(UNKNOWN, |a| a.1);
                    self.walk(id, rest, bindings, out)
                }
                Some((Key::Keys, rest)) => {
                    for (_, _, id) in fields {
                        if self.remaining == 0 {
                            out.partial = true;
                            self.truncated = true;
                            break;
                        }
                        self.walk(*id, rest, bindings, out);
                    }
                }
                Some((Key::Values, rest)) => {
                    let rest = rest.strip_suffix(&[Key::Each]).unwrap_or(rest);
                    for (_, id, _) in fields {
                        if self.remaining == 0 {
                            out.partial = true;
                            self.truncated = true;
                            break;
                        }
                        self.walk(*id, rest, bindings, out);
                    }
                }
                _ => out.partial = true,
            },
            Value::Parameter(name, idx) => {
                let Some(f) = p.functions.get(name).filter(|f| !f.ambiguous) else {
                    out.partial = true;
                    return;
                };
                let (param, default) = &f.params[*idx];
                self.path.push(format!("{name}({param})"));
                if let Some((&call, rest)) = bindings.split_last() {
                    if matches!(&p.values[call],Value::Call(n,_) if n==name) {
                        let id = self.arg(call, *idx, param, *default);
                        self.walk(id, keys, rest, out);
                        return;
                    }
                }
                if let Some(calls) = p.calls.get(name) {
                    if calls.len() > MAX_FAN {
                        self.truncated = true;
                        out.partial = true;
                    }
                    for &call in calls.iter().take(MAX_FAN) {
                        if self.remaining == 0 {
                            out.partial = true;
                            self.truncated = true;
                            break;
                        }
                        let value = self.arg(call, *idx, param, *default);
                        let saved = self.conditions.clone();
                        // Different screen calls select whole argument tuples,
                        // not independently chosen values of each parameter.
                        // Re-evaluate formal guards (e.g. a role selecting text
                        // vs. an image) against the same argument tuple.
                        let formal = saved.predicates().filter(|f|matches!(p.values.get(f.symbol),Some(Value::Parameter(owner,_)) if owner==name)).cloned();
                        if !self.feasible(formal, &[call], out)
                            || p.paths.nodes.get(&call).is_some_and(|guards| {
                                !self.feasible(guards.iter().cloned(), bindings, out)
                            })
                        {
                            self.conditions = saved;
                            continue;
                        }
                        match self.conditions.add(paths::Fact::call(f.invocation, call)) {
                            Ok(true) => self.walk(value, keys, bindings, out),
                            Ok(false) => (),
                            Err(()) => {
                                out.partial = true;
                                self.truncated = true;
                            }
                        }
                        self.conditions = saved;
                    }
                } else {
                    self.walk(*default, keys, bindings, out)
                }
            }
            Value::Call(name, _) => {
                let Some(f) = p.functions.get(name).filter(|f| !f.ambiguous) else {
                    out.partial = true;
                    return;
                };
                self.path.push(format!("{name}()"));
                let mut bound = bindings.to_vec();
                bound.push(id);
                if let Some((Key::Field(k), rest)) = keys.split_last() {
                    if let Some(&field) = f.fields.get(k) {
                        self.walk(field, rest, &bound, out);
                        return;
                    }
                }
                if f.results.is_empty() {
                    out.partial = true;
                    return;
                }
                self.union(&f.results, keys, &bound, out);
            }
            Value::Typed(types::Op::DefaultValue(_, fallback)) => {
                self.walk(*fallback, keys, bindings, out)
            }
            Value::Transform(op, base) if keys.is_empty() => {
                if matches!(op, Transform::Paragraph)
                    && (p.functions.contains_key("_p") || p.globals.contains_key("_p"))
                {
                    out.partial = true;
                    return;
                }
                self.path.push(op.label().to_string());
                let mut sources = Values::default();
                self.walk(*base, &[], bindings, &mut sources);
                out.partial |= sources.partial;
                if out.template.is_none() {
                    out.template = sources.template;
                }
                for mut k in sources.items {
                    if out.items.len() >= MAX_FAN || !self.charge(k.text.len() / 64 + 1) {
                        self.truncated = true;
                        out.partial = true;
                        break;
                    }
                    if let Some(text) = op.apply(&k.text) {
                        k.text = text;
                        k.kind = "字符串变换";
                        out.items.push(k);
                    } else {
                        out.partial = true;
                    }
                }
            }
            Value::Tooltip(owner)
                if keys.is_empty()
                    && !p.functions.contains_key("GetTooltip")
                    && !p.globals.contains_key("GetTooltip") =>
            {
                self.path.push("GetTooltip()".into());
                self.tooltip(owner, bindings, out);
            }
            Value::Concat(parts) if keys.is_empty() => self.concat(parts, bindings, out),
            _ => out.partial = true,
        }
    }
    // Only 'use' embeds widgets in the same screen. Follow each invocation
    // with its arguments intact; a separate Show cannot supply this tooltip.
    fn tooltip(&mut self, owner: &str, bindings: &[Id], out: &mut Values) {
        let p = self.program;
        if bindings.len() + self.stack.len() >= MAX_DEPTH || !self.spend() {
            self.truncated = true;
            out.partial = true;
            return;
        }
        if let Some(ids) = p.tips.get(owner) {
            self.union(ids, &[], bindings, out);
        }
        if let Some(calls) = p.uses.get(owner) {
            if calls.len() > MAX_FAN {
                self.truncated = true;
                out.partial = true;
            }
            for &call in calls.iter().take(MAX_FAN) {
                if !self.spend() {
                    self.truncated = true;
                    out.partial = true;
                    break;
                }
                if bindings.contains(&call) {
                    out.partial = true;
                    continue;
                }
                let Value::Call(name, _) = &p.values[call] else {
                    continue;
                };
                let mut bound = bindings.to_vec();
                bound.push(call);
                let saved = self.conditions.clone();
                if p.paths
                    .nodes
                    .get(&call)
                    .is_none_or(|guards| self.feasible(guards.iter().cloned(), bindings, out))
                {
                    self.tooltip(name, &bound, out);
                }
                self.conditions = saved;
            }
        }
    }
    fn concat(&mut self, parts: &[Id], bindings: &[Id], out: &mut Values) {
        let mut prefix: Vec<Candidate> = vec![];
        for (i, &id) in parts.iter().enumerate() {
            let mut part = Values::default();
            self.walk(id, &[], bindings, &mut part);
            if part.partial || part.items.is_empty() {
                out.partial = true;
                out.template = part.template.or_else(|| {
                    prefix.into_iter().next().map(|mut k| {
                        k.kind = "待确认模板";
                        k.text.push('…');
                        k
                    })
                });
                return;
            }
            if i == 0 {
                prefix = part.items;
                continue;
            }
            // Only combine sets whose alternatives have distinct guards.
            // Opaque unions (e.g. list elements) still cannot be cross-joined.
            if prefix.len() > 1 && part.items.len() > 1 {
                for set in [&prefix, &part.items] {
                    if set.len() > paths::MAX_ALTERNATIVES || !self.charge(set.len() * set.len()) {
                        self.truncated = true;
                        out.partial = true;
                        return;
                    }
                    for (j, c) in set.iter().enumerate() {
                        if set[..j]
                            .iter()
                            .any(|v| !c.conditions.disjoint(&v.conditions))
                        {
                            out.partial = true;
                            return;
                        }
                    }
                }
            }
            let max = if prefix.len() > 1 && part.items.len() > 1 {
                paths::MAX_ALTERNATIVES
            } else {
                MAX_FAN
            };
            let mut next = Vec::new();
            for a in prefix {
                for b in &part.items {
                    let mut guards = a.conditions.clone();
                    let result = guards.merge(&b.conditions);
                    if !self.spend() || result.is_err() {
                        self.truncated = true;
                        out.partial = true;
                        return;
                    }
                    if result == Ok(false) {
                        continue;
                    }
                    if next.len() >= max || a.text.len() + b.text.len() > MAX_TEXT {
                        self.truncated = true;
                        out.partial = true;
                        return;
                    }
                    let mut k = a.clone();
                    k.conditions = guards;
                    k.text.push_str(&b.text);
                    k.kind = "模板";
                    next.push(k);
                }
            }
            prefix = next;
        }
        out.items.extend(prefix);
    }
}

fn eligible(s: &str) -> bool {
    let v = s.trim();
    if v.is_empty()
        || v.contains("://")
        || v.starts_with('#') && v[1..].chars().all(|c| c.is_ascii_hexdigit())
        || identifier(v) && v.contains('_')
        || v.contains('\\')
        || (!v.contains(' ')
            && !v.contains('{')
            && (v.starts_with('/') || v.matches('/').count() > 1))
        || v.to_ascii_lowercase()
            .rsplit_once('.')
            .is_some_and(|(_, ext)| {
                matches!(
                    ext,
                    "png"
                        | "webp"
                        | "jpg"
                        | "jpeg"
                        | "gif"
                        | "mp3"
                        | "ogg"
                        | "mp4"
                        | "webm"
                        | "wav"
                        | "ttf"
                        | "otf"
                        | "rpy"
                        | "rpyc"
                        | "json"
                )
            })
    {
        return false;
    }
    let Ok(ranges) = crate::control_ranges(s) else {
        return false;
    };
    let mut last = 0;
    let mut visible = false;
    for r in ranges {
        visible |= s[last..r.start].chars().any(char::is_alphabetic);
        last = r.end;
    }
    (visible || s[last..].chars().any(char::is_alphabetic)) && crate::validate(s, s).is_ok()
}
fn example(k: Candidate) -> Example {
    Example {
        file: k.loc.file.to_string(),
        line: k.loc.line,
        source: k.text,
        kind: k.kind,
        path: k.path,
    }
}
impl Program {
    pub(crate) fn finish(
        self,
        entries: &mut Vec<Entry>,
        scenes: &mut Vec<Scene>,
        existing: &HashSet<String>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Report, String> {
        let mut report = Report {
            sites: self.sites.len() + self.skipped,
            unknown: self.skipped,
            truncated: self.truncated,
            ..Report::default()
        };
        if self.sites.is_empty() && self.audit.is_empty() {
            return Ok(report);
        }
        let mut w = Walker {
            conditions: Default::default(),
            program: &self,
            stack: vec![],
            steps: 0,
            remaining: 0,
            truncated: false,
            path: vec!["显示".into()],
        };
        let old: HashSet<&str> = entries.iter().map(|e| e.source.as_str()).collect();
        let mut added = BTreeSet::new();
        let mut fresh = Vec::new();
        let mut bytes = 0;
        let mut examples = Vec::new();
        let mut paths = HashSet::new();
        let mut kinds = HashSet::new();
        for (site_index, &(sink, id)) in self.sites.iter().enumerate() {
            w.path[0] = sink.into();
            if cancelled() {
                return Err(crate::SCAN_CANCELLED.into());
            }
            let mut out = Values::default();
            w.remaining = 16384;
            w.conditions = Default::default();
            if self
                .paths
                .sites
                .get(&site_index)
                .is_none_or(|facts| w.feasible(facts.iter().cloned(), &[], &mut out))
            {
                w.walk(id, &[], &[], &mut out);
                report.analysis.track(
                    &self,
                    site_index,
                    out.partial,
                    out.items.iter().map(|k| k.text.as_str()),
                );
            }
            let mut resolved = false;
            if let Some(k) = out.template {
                if report.examples.len() < 30
                    && (kinds.insert((k.kind, sink))
                        || report.examples.len() < 18 && paths.insert(k.path.clone()))
                {
                    report.examples.push(example(k))
                }
            }
            for k in out.items {
                if added.contains(&k.text) {
                    resolved = true;
                    continue;
                }
                if !eligible(&k.text) {
                    out.partial = true;
                    continue;
                }
                if old.contains(k.text.as_str()) {
                    bytes += k.text.len() + 48;
                    if bytes > 32 << 20 {
                        report.truncated = true;
                        out.partial = true;
                        break;
                    }
                    added.insert(k.text);
                    resolved = true;
                    continue;
                }
                bytes += k.text.len() * 2
                    + k.loc.file.len()
                    + std::mem::size_of::<Entry>()
                    + std::mem::size_of::<Scene>();
                if bytes > 32 << 20 {
                    report.truncated = true;
                    out.partial = true;
                    break;
                }
                resolved = true;
                added.insert(k.text.clone());
                fresh.push(Entry {
                    source: k.text.clone(),
                    file: k.loc.file.to_string(),
                    line: k.loc.line,
                    kind: Kind::Interface,
                    speaker: None,
                });
                if !existing.contains(&k.text) {
                    report.added += 1;
                    if report.examples.len() < 30
                        && (kinds.insert((k.kind, sink))
                            || report.examples.len() < 18 && paths.insert(k.path.clone()))
                    {
                        report.examples.push(example(k));
                    } else if examples.len() < 30 {
                        examples.push(example(k));
                    }
                }
            }
            if !resolved {
                report.unknown += 1
            } else if out.partial {
                report.partial += 1
            } else {
                report.resolved += 1
            }
        }
        report.display_keys = added;
        report.truncated |= w.truncated;
        self.finish_analysis(&mut report, cancelled)?;
        report
            .examples
            .sort_by_key(|k| match k.path.last().map(String::as_str) {
                Some("text (未标 !t)") => 0,
                _ if k.kind == "容器" && k.path.iter().any(|p| p.contains('(')) => 1,
                _ if k.kind == "变量" => 2,
                _ => 3,
            });
        report
            .examples
            .extend(examples.into_iter().take(30 - report.examples.len()));
        entries.extend(fresh);
        scenes.resize_with(entries.len(), Scene::default);
        Ok(report)
    }
}
