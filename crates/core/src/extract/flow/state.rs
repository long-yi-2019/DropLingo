//! Translation semantics are independent of value recovery. A visible key and
//! a translated wrapper do not establish that each substitution was looked up.
use super::*;
use std::collections::BTreeSet;

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub sites: usize,
    pub lookup: usize,
    pub raw: usize,
    pub mixed: usize,
    pub unknown: usize,
    pub checked: bool,
    pub covered: usize,
    pub ineffective: usize,
    pub missing: usize,
    pub unverified: usize,
    pub skipped: usize,
    pub risks: usize,
    pub findings: Vec<types::Finding>,
    pub repairable: usize,
    pub repaired: usize,
    pub examples: Vec<Preview>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Preview {
    pub file: String,
    pub line: usize,
    pub source: String,
    pub state: &'static str,
    pub reason: &'static str,
    pub before: String,
    pub after: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Raw,
    Lookup,
    Mixed,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Site {
    file: Arc<str>,
    line: usize,
    source: String,
    state: State,
    keys: Vec<String>,
    safe_pair: bool,
    finding: Option<Box<types::Finding>>,
}
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Analysis {
    sites: Vec<Site>,
    pending: Vec<usize>,
    unknown: usize,
    bytes: usize,
    disabled: bool,
}

impl Analysis {
    fn push(&mut self, site: Site) {
        let size = site.finding.as_ref().map_or(0, |f| {
            f.source.len()
                + f.file.len()
                + f.candidates.iter().map(|s| s.len() + 24).sum::<usize>()
                + 256
        }) + site.source.len()
            + site.keys.iter().map(|s| s.len() + 24).sum::<usize>()
            + std::mem::size_of::<Site>();
        if self.bytes + size > 16 << 20 || self.sites.len() >= MAX_SITES {
            self.disabled = true;
            self.unknown += 1;
            return;
        }
        self.bytes += size;
        self.sites.push(site);
    }
    pub(super) fn track<'a>(
        &mut self,
        p: &Program,
        index: usize,
        partial: bool,
        keys: impl Iterator<Item = &'a str>,
    ) {
        if p.audit.replaced.contains(&index) {
            return;
        }
        let Some(loc) = p.audit.locations.get(index) else {
            self.unknown += 1;
            return;
        };
        let mut distinct = BTreeSet::new();
        if !partial {
            for text in keys {
                if !text.trim().is_empty() {
                    distinct.insert(text);
                }
            }
        }
        if distinct.is_empty() {
            self.pending.push(index);
            return;
        }
        // At a plain text sink Ren'Py looks up the displayed string. Embedded
        // substitutions are tracked separately by Observer below.
        self.push(Site {
            file: loc.file.clone(),
            line: loc.line,
            source: distinct.first().unwrap().to_string(),
            keys: distinct.into_iter().map(str::to_owned).collect(),
            state: State::Lookup,
            safe_pair: false,
            finding: None,
        });
    }
}

#[derive(Default)]
pub(super) struct Audit {
    locations: Vec<Loc>,
    expressions: HashMap<usize, String>,
    replaced: HashSet<usize>,
    pairs: Vec<Observed>,
    counts: HashMap<String, usize>,
    pub(super) indices: HashMap<Id, Id>,
    pub(super) open_fields: HashSet<Id>,
    pub(super) writes: HashSet<String>,
    pub(super) stale: HashSet<Id>,
    pub(super) unbound: HashSet<String>,
    pub(super) wrapped: HashSet<Id>,
    bytes: usize,
    disabled: bool,
}
impl Audit {
    pub(super) fn is_empty(&self) -> bool {
        self.pairs.is_empty()
    }
}
struct Observed {
    loc: Loc,
    source: String,
    screen: Option<String>,
    args: Vec<(String, Option<Id>, bool)>,
    guards: Vec<paths::Fact>,
}
#[derive(Default)]
pub(in crate::extract) struct Observer {
    screen: Option<(usize, String)>,
}

impl Observer {
    pub(in crate::extract) fn statement(
        &mut self,
        unit: &Unit,
        p: &mut Program,
        indent: usize,
        t: &[Token<'_>],
        parent: Scope,
        start: usize,
    ) {
        let loc = Loc {
            file: unit.file.clone(),
            line: t[0].line,
        };
        let a = &mut p.audit;
        if start < p.sites.len() && a.bytes < 8 << 20 {
            let expr = t
                .iter()
                .take(42)
                .map(|x| x.code.chars().take(100).collect::<String>())
                .collect::<Vec<_>>()
                .join(" ");
            for i in start..p.sites.len() {
                if a.bytes >= 8 << 20 {
                    break;
                }
                let s = expr.chars().take(200).collect::<String>();
                a.bytes += s.len() + 48;
                a.expressions.insert(i, s);
            }
        }
        a.locations.resize(p.sites.len(), loc.clone());
        if self.screen.as_ref().is_some_and(|(n, _)| indent <= *n) {
            self.screen = None
        }
        let head = t[0].code;
        if matches!(head, "screen" | "init") {
            if let Some(i) = t.iter().take(5).position(|t| t.code == "screen") {
                if identifier(code(t, i + 1)) {
                    self.screen = Some((indent, format!("screen {}", t[i + 1].code)))
                }
            }
        }
        if a.disabled {
            return;
        }
        if t.len() > MAX_STATEMENT {
            a.disabled = true;
            return;
        }
        // Reject mutable records and unbound screen invocations even when
        // one of the other callers happens to supply provably safe values.
        let mut code_tokens = if head == "$" { &t[1..] } else { t };
        let deleting = code(code_tokens, 0) == "del";
        if deleting {
            code_tokens = &code_tokens[1..]
        }
        // The store shorthand can override a global defined in another file.
        // Do not rely on the initial type when a later direct write is opaque.
        if code(code_tokens, 0) == "store"
            && code(code_tokens, 1) == "."
            && identifier(code(code_tokens, 2))
            && code(code_tokens, 3) == "="
            && code(code_tokens, 4) != "="
        {
            let field = code_tokens[2].code;
            a.writes.insert(field.into());
            a.bytes += field.len() + 32;
        }
        let owner = code(code_tokens, 0);
        if identifier(owner) {
            let mut pos = 1;
            while code(code_tokens, pos) == "[" {
                let Some(end) = close(code_tokens, pos) else {
                    break;
                };
                pos = end;
            }
            let subscript_write = pos > 1
                && (deleting
                    || code(code_tokens, pos) == "=" && code(code_tokens, pos + 1) != "="
                    || code(code_tokens, pos + 1) == "=");
            let mutator = code(code_tokens, pos) == "."
                && matches!(
                    code(code_tokens, pos + 1),
                    "update"
                        | "pop"
                        | "clear"
                        | "setdefault"
                        | "popitem"
                        | "__setitem__"
                        | "__delitem__"
                );
            if subscript_write || mutator {
                a.bytes += owner.len() + 32;
                a.writes.insert(owner.into());
                // A write through a local alias affects the original record too.
                let mut node = unit.local(owner);
                for _ in 0..MAX_DEPTH {
                    match node.and_then(|id| p.values.get(id)) {
                        Some(Value::Name(n, inner)) => {
                            a.bytes += n.len() + 32;
                            a.writes.insert(n.clone());
                            node = Some(*inner)
                        }
                        Some(Value::Global(n)) => {
                            a.bytes += n.len() + 32;
                            a.writes.insert(n.clone());
                            break;
                        }
                        Some(Value::Read(inner, _)) => node = Some(*inner),
                        _ => break,
                    }
                }
            }
        }
        for (i, token) in t.iter().enumerate() {
            if matches!(token.code, "Show" | "ShowMenu")
                && code(t, i + 1) == "("
                && code(t, i + 3) != ","
            {
                if let Some(name) = t
                    .get(i + 2)
                    .copied()
                    .and_then(string)
                    .filter(|s| identifier(s))
                {
                    a.bytes += name.len() + 40;
                    a.unbound.insert(format!("screen {name}"));
                }
            }
        }
        // Count literal uses outside display statements too: changing a global
        // translate-None key can affect every screen that shares that template.
        for token in t {
            if token
                .literal()
                .is_none_or(|s| s.len() > MAX_TEXT || !s.contains(['[', '\\']))
            {
                continue;
            }
            if let Some(s) = string(*token).filter(|s| pair(s).is_some()) {
                a.bytes += s.len() + 32;
                *a.counts.entry(s).or_default() += 1;
            }
        }
        if a.bytes >= 8 << 20 {
            a.disabled = true;
            return;
        }
        if !matches!(head, "text" | "textbutton") || parent == Scope::MarkedOnly {
            return;
        }
        let Some(token) = (match &t[1..] {
            [x, ..]
                if x.literal().is_some() && t.get(2).is_none_or(|x| x.word() || x.code == ":") =>
            {
                Some(*x)
            }
            [mark, l, x, r, ..]
                if mark.code == "_"
                    && l.code == "("
                    && r.code == ")"
                    && t.get(5).is_none_or(|x| x.word() || x.code == ":") =>
            {
                Some(*x)
            }
            _ => None,
        }) else {
            return;
        };
        let Some(source) = string(token).filter(|s| s.contains('[')) else {
            return;
        };
        let Ok(ranges) = crate::control_ranges(&source) else {
            return;
        };
        let mut args = vec![];
        for range in ranges {
            let text = &source[range];
            if !text.starts_with('[') {
                continue;
            }
            let arg = &text[1..text.len() - 1];
            let (name, flags) = arg.split_once('!').unwrap_or((arg, ""));
            if !identifier(name) || args.len() >= 8 || !flags.chars().all(|c| "tq".contains(c)) {
                return;
            }
            args.push((name.to_owned(), unit.local(name), flags.contains('t')));
        }
        if args.is_empty() {
            return;
        }
        let guards = unit.conditions();
        a.bytes += source.len() + args.len() * 160 + 128 + std::mem::size_of_val(guards.as_slice());
        if a.bytes > 8 << 20 {
            a.disabled = true;
            return;
        }
        a.replaced.extend(start..p.sites.len());
        a.pairs.push(Observed {
            guards,
            loc,
            source,
            screen: self.screen.as_ref().map(|x| x.1.clone()),
            args,
        });
    }
}

/// Only two unformatted identifiers with a literal separator qualify. No
/// recomposition of code, expressions, formatting or additional conversions.
fn pair(s: &str) -> Option<(&str, &str)> {
    fn field(s: &str) -> Option<&str> {
        let s = s.trim().strip_prefix('[')?.strip_suffix(']')?;
        identifier(s).then_some(s)
    }
    let (a, b) = s.split_once([':', '：'])?;
    let (a, b) = (field(a)?, field(b)?);
    (a != b).then_some((a, b))
}
pub(crate) fn decorate(source: &str, target: &str) -> Option<String> {
    if pair(source)? != pair(target)? {
        return None;
    }
    crate::validate(source, target).ok()?;
    Some(target.replace(']', "!t]"))
}
pub(crate) fn undecorate(source: &str, rendered: &str) -> Option<String> {
    let plain = rendered.replace("!t]", "]");
    (decorate(source, &plain)? == rendered).then_some(plain)
}

impl Program {
    fn unwrap_alias(&self, mut id: Id, steps: &mut usize) -> Option<Id> {
        for _ in 0..MAX_DEPTH {
            *steps = steps.checked_sub(1)?;
            if self.audit.wrapped.contains(&id) {
                return None;
            }
            match self.values.get(id)? {
                Value::Name(n, _) | Value::Global(n) if self.audit.writes.contains(n) => {
                    return None
                }
                Value::Name(_, arg) => id = *arg,
                Value::Global(n) => {
                    let [only] = self.globals.get(n)?.as_slice() else {
                        return None;
                    };
                    id = *only;
                }
                _ => return Some(id),
            }
        }
        None
    }

    // A successful records[key] followed by a field read proves the key and
    // value belong to the same finite table, even for random selections. Do
    // not use a guessed variable name, or associate arguments from two calls.
    fn catalog(&self, obs: &Observed, steps: &mut usize) -> Option<Vec<String>> {
        let (left, right) = pair(&obs.source)?;
        let screen = obs.screen.as_ref()?;
        if self.audit.unbound.contains(screen)
            || self.functions.get(screen)?.ambiguous
            || obs.args.iter().any(|(_, id, _)| {
                id.is_some_and(
                    |id| !matches!(self.values.get(id),Some(Value::Parameter(n,_)) if n==screen),
                )
            })
        {
            return None;
        }
        let calls = self.calls.get(screen)?;
        if calls.is_empty() || calls.len() > MAX_FAN {
            return None;
        }
        let mut keys = BTreeSet::new();
        let mut tables = HashSet::new();
        let mut bytes = 0;
        for &call in calls {
            let Value::Call(_, args) = &self.values[call] else {
                return None;
            };
            *steps = steps.checked_sub(args.len() + 1)?;
            let get = |name: &str| -> Option<Id> {
                let mut values = args.iter().filter(|(k, _)| k.as_deref() == Some(name));
                let id = values.next()?.1;
                values.next().is_none().then_some(id)
            };
            let key = get(left)?;
            let detail = get(right)?;
            if !matches!(
                self.values.get(self.unwrap_alias(key, steps)?),
                Some(Value::Read(_, Key::Each))
            ) {
                return None;
            }
            let Value::Read(record, Key::Field(field)) =
                self.values.get(self.unwrap_alias(detail, steps)?)?
            else {
                return None;
            };
            let index = self.unwrap_alias(*record, steps)?;
            if self.audit.indices.get(&index) != Some(&key) {
                return None;
            }
            let Value::Read(base, Key::Each) = self.values.get(index)? else {
                return None;
            };
            let table = self.unwrap_alias(*base, steps)?;
            if !tables.insert((table, field)) {
                continue;
            }
            let Value::Fields(records) = self.values.get(table)? else {
                return None;
            };
            if self.audit.open_fields.contains(&table)
                || records.is_empty()
                || records.len() > MAX_FAN
            {
                return None;
            }
            for (title, row, key_id) in records {
                *steps = steps.checked_sub(1)?;
                if *key_id == UNKNOWN || !natural(title) || title.contains(['[', '{']) {
                    return None;
                }
                if self.audit.open_fields.contains(row) {
                    return None;
                }
                let Value::Fields(fields) = self.values.get(*row)? else {
                    return None;
                };
                *steps = steps.checked_sub(fields.len())?;
                let (_, id, _) = fields.iter().rev().find(|(k, _, _)| k == field)?;
                let Value::Text(body, _) = self.values.get(*id)? else {
                    return None;
                };
                if !natural(body) {
                    return None;
                }
                bytes += title.len() + body.len();
                if bytes > 1 << 20 {
                    return None;
                }
                keys.insert(title);
                keys.insert(body);
            }
        }
        Some(keys.into_iter().cloned().collect())
    }

    fn facts(
        &self,
        id: Id,
        looked: bool,
        depth: usize,
        steps: &mut usize,
        result: &mut Facts,
    ) -> Option<()> {
        *steps = steps.checked_sub(1)?;
        if depth >= MAX_DEPTH || result.keys.len() >= MAX_FAN {
            return None;
        }
        let looked = looked || self.audit.wrapped.contains(&id);
        match self.values.get(id)? {
            Value::Text(s, _) if natural(s) => {
                result.raw |= !looked;
                result.lookup |= looked;
                result.keys.insert(s.clone());
            }
            Value::Name(_, v) => self.facts(*v, looked, depth + 1, steps, result)?,
            Value::Global(_) | Value::Phi(_) => {
                let ids = match &self.values[id] {
                    Value::Global(n) => self.globals.get(n)?,
                    Value::Phi(ids) => ids,
                    _ => unreachable!(),
                };
                for &v in ids {
                    self.facts(v, looked, depth + 1, steps, result)?
                }
            }
            _ => return None,
        }
        Some(())
    }

    pub(super) fn finish_analysis(
        &self,
        report: &mut Report,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(), String> {
        let a = &mut report.analysis;
        a.disabled |= self.audit.disabled || report.truncated;
        a.unknown += self.skipped;
        let mut engine = types::Engine::new(self);
        for index in std::mem::take(&mut a.pending) {
            if cancelled() {
                return Err(crate::SCAN_CANCELLED.into());
            }
            let loc = &self.audit.locations[index];
            let (sink, id) = self.sites[index];
            let source = self
                .audit
                .expressions
                .get(&index)
                .map_or(sink, String::as_str);
            engine.guards = self.paths.sites.get(&index).cloned().unwrap_or_default();
            let f = engine.explain(&loc.file, loc.line, source, &[id], false);
            a.push(Site {
                file: loc.file.clone(),
                line: loc.line,
                source: source.into(),
                state: State::Unknown,
                keys: vec![],
                safe_pair: false,
                finding: Some(Box::new(f)),
            });
        }
        let mut remaining = MAX_STEPS;
        for obs in &self.audit.pairs {
            if cancelled() {
                return Err(crate::SCAN_CANCELLED.into());
            }
            let limit = remaining.min(16384);
            let mut steps = limit;
            let mut safe_pair = false;
            let mut facts = Facts::default();
            let mut unknown = false;
            if let Some(keys) = self.catalog(obs, &mut steps) {
                facts.keys.extend(keys);
                facts.raw = true;
                safe_pair = self.audit.counts.get(&obs.source) == Some(&1);
            } else {
                for (name, local, flag) in &obs.args {
                    let values = if let Some(id) = local {
                        std::slice::from_ref(id)
                    } else if obs
                        .screen
                        .as_ref()
                        .is_some_and(|n| self.calls.contains_key(n))
                    {
                        unknown = true;
                        break;
                    } else if let Some(ids) = self.globals.get(name) {
                        ids
                    } else {
                        unknown = true;
                        break;
                    };
                    if values
                        .iter()
                        .any(|&id| self.facts(id, *flag, 0, &mut steps, &mut facts).is_none())
                    {
                        unknown = true;
                        break;
                    }
                }
            }
            remaining -= limit - steps;
            if steps == 0 {
                a.disabled = true;
            }
            let state = match (facts.raw, facts.lookup, unknown) {
                (_, _, true) | (false, false, _) => State::Unknown,
                (true, true, _) => State::Mixed,
                (true, false, _) => State::Raw,
                (false, true, _) => State::Lookup,
            };
            let finding = (state == State::Unknown
                || state == State::Raw && !safe_pair && types::enumeration(&facts.keys))
            .then(|| {
                engine.guards.clone_from(&obs.guards);
                engine.screen = obs.screen.as_deref();
                let mut values = Vec::new();
                for (_, local, _) in &obs.args {
                    if let Some(id) = local {
                        values.push(*id)
                    } else {
                        values.push(UNKNOWN)
                    }
                }
                engine.names = obs
                    .args
                    .iter()
                    .map(|(n, id, _)| if id.is_none() { Some(n.clone()) } else { None })
                    .collect();
                Box::new(engine.explain(&obs.loc.file, obs.loc.line, &obs.source, &values, true))
            });
            a.push(Site {
                finding,
                file: obs.loc.file.clone(),
                line: obs.loc.line,
                source: obs.source.clone(),
                state,
                keys: facts.keys.into_iter().collect(),
                safe_pair,
            });
        }
        Ok(())
    }
}

#[derive(Default)]
struct Facts {
    keys: BTreeSet<String>,
    raw: bool,
    lookup: bool,
}

fn natural(s: &str) -> bool {
    let s = s.trim();
    !s.is_empty()
        && s.chars().any(char::is_alphabetic)
        && !s.contains("://")
        && !s.contains('\\')
        && !(identifier(s) && s.contains('_'))
        && !s.starts_with('#')
        && !s.starts_with('/')
        && !s.contains('\r')
        && !s
            .to_ascii_lowercase()
            .rsplit_once('.')
            .is_some_and(|(_, ext)| {
                matches!(
                    ext,
                    "png"
                        | "webp"
                        | "jpeg"
                        | "jpg"
                        | "gif"
                        | "ttf"
                        | "ogg"
                        | "mp3"
                        | "rpy"
                        | "rpyc"
                        | "json"
                )
            })
}

type Rows = BTreeMap<String, String>;
impl Report {
    pub fn translation_state(&self, patch: Option<&crate::ParsedPatch>) -> Status {
        self.assess(patch.map(|p| &p.translations), patch.map(|p| &p.lookups))
            .0
    }
    pub(crate) fn approved(&self, rows: &Rows) -> BTreeSet<String> {
        self.assess(Some(rows), None).1
    }
    fn assess(
        &self,
        rows: Option<&Rows>,
        applied: Option<&BTreeSet<String>>,
    ) -> (Status, BTreeSet<String>) {
        let a = &self.analysis;
        let mut result = Status {
            sites: a.sites.len() + a.unknown,
            unknown: a.unknown,
            unverified: a.unknown,
            checked: rows.is_some(),
            ..Status::default()
        };
        let mut pending = BTreeSet::new();
        let mut others = Vec::new();
        for item in a
            .sites
            .iter()
            .filter(|s| matches!(s.state, State::Raw | State::Mixed))
            .chain(a.sites.iter().filter(|s| s.state == State::Lookup))
            // Keep the capped example list useful when counters and player
            // input outnumber actionable findings.
            .chain(a.sites.iter().filter(|s| s.state == State::Unknown))
        {
            let source = &item.source;
            let state = match item.state {
                State::Raw => {
                    result.raw += 1;
                    "raw"
                }
                State::Lookup => {
                    result.lookup += 1;
                    "lookup"
                }
                State::Mixed => {
                    result.mixed += 1;
                    "mixed"
                }
                State::Unknown => {
                    result.unknown += 1;
                    "unknown"
                }
            };
            if let Some(f) = &item.finding {
                if result.findings.len() < 2048 {
                    result.findings.push(*f.clone())
                }
                match f.kind {
                    "skip" => {
                        result.skipped += 1;
                        continue;
                    }
                    "risk" => {
                        result.risks += 1;
                        continue;
                    }
                    _ if item.state != State::Unknown => {
                        result.unverified += 1;
                        continue;
                    }
                    _ => (),
                }
            }
            let mut before = String::new();
            let mut after = String::new();
            let mut priority = false;
            let reason = match rows {
                _ if item.state == State::Unknown => {
                    result.unverified += 1;
                    "变量值无法静态确认"
                }
                None => "安装补丁后核对译表",
                Some(table)
                    if item
                        .keys
                        .iter()
                        .any(|key| table.get(key).is_none_or(|t| t == key))
                        || item.safe_pair && !table.contains_key(source) =>
                {
                    result.missing += 1;
                    "缺少译文或仍保留原文"
                }
                Some(_) if item.state == State::Lookup => {
                    result.covered += 1;
                    continue;
                }
                Some(table) => {
                    if item.safe_pair && !a.disabled {
                        if let Some(target) = table.get(source) {
                            if let Some(updated) = decorate(source, target) {
                                before = target.clone();
                                after = updated;
                                priority = true;
                            }
                        }
                    }
                    if priority && applied.is_some_and(|set| set.contains(source)) {
                        before.clear();
                        after.clear();
                        priority = false;
                        result.repaired += 1;
                        result.covered += 1;
                        "已在补丁中添加变量翻译查找"
                    } else {
                        result.ineffective += 1;
                        if priority {
                            pending.insert(source.clone());
                            "名称与说明来自同一张已翻译的表，可为插值补充翻译查找"
                        } else {
                            "变量未全部查找译文，无法确认可安全修改"
                        }
                    }
                }
            };
            let list = if priority || rows.is_none() && item.safe_pair {
                &mut result.examples
            } else {
                &mut others
            };
            if list.len() < 30 {
                list.push(Preview {
                    file: item.file.to_string(),
                    line: item.line,
                    source: item.source.clone(),
                    state,
                    reason,
                    before,
                    after,
                });
            }
        }
        result.repairable = pending.len();
        result
            .examples
            .extend(others.into_iter().take(30 - result.examples.len()));
        (result, pending)
    }
}
