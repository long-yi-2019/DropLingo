use super::*;

// A structured local CFG. Only definitions written on an arm need to be
// saved. Leaving a join with no else retains the incoming value as an edge.
impl Unit {
    pub(in crate::extract) fn new(file: &str) -> Self {
        Self {
            file: file.into(),
            blocks: vec![Block::new(0, Body::File)],
            skip_below: None,
        }
    }
    pub(super) fn screen_name(&self) -> Option<&str> {
        if let Body::Screen(name) = &self.scope().body {
            return Some(name);
        }
        None
    }
    fn scope(&self) -> &Block {
        self.blocks
            .iter()
            .rev()
            .find(|b| !matches!(b.body, Body::Join { .. }))
            .unwrap()
    }
    pub(super) fn local(&self, name: &str) -> Option<Id> {
        for b in self.blocks.iter().rev() {
            if let Some(id) = b.vars.get(name) {
                return Some(*id);
            }
            if !matches!(b.body, Body::Join { .. }) {
                break;
            }
        }
        None
    }
    pub(super) fn lookup(&self, p: &mut Program, name: &str) -> Id {
        if !identifier(name) {
            return UNKNOWN;
        }
        self.local(name).unwrap_or_else(|| {
            *self
                .scope()
                .refs
                .borrow_mut()
                .entry(name.into())
                .or_insert_with(|| p.node(Value::Global(name.into())))
        })
    }

    fn define(&mut self, p: &mut Program, name: &str, id: Id) {
        if !identifier(name) {
            return;
        }
        if self
            .blocks
            .iter()
            .rev()
            .take_while(|b| matches!(b.body, Body::Join { .. }))
            .any(|b| matches!(&b.body,Body::Join{tests,..} if tests.is_empty()))
        {
            if let Some(earlier) = self.local(name) {
                p.audit.stale.insert(earlier);
            }
        }
        let id = p.node(Value::Name(name.into(), id));
        let unit = self.scope();
        if matches!(unit.body, Body::File | Body::Label) || unit.globals.contains(name) {
            let guards = self.conditions();
            if id != UNKNOWN && !guards.is_empty() {
                p.guarded_node(id, guards);
            }
            p.globals.entry(name.into()).or_default().push(id);
        }
        self.blocks.last_mut().unwrap().vars.insert(name.into(), id);
    }

    fn leave(&mut self, p: &mut Program, indent: usize, t: &[Token<'_>]) -> bool {
        let head = t[0].code;
        while self.blocks.len() > 1 && self.blocks.last().unwrap().indent >= indent {
            let mut b = self.blocks.pop().unwrap();
            if let Body::Join {
                arms,
                exhaustive,
                tests,
                returns,
            } = &mut b.body
            {
                arms.push(std::mem::take(&mut b.vars));
                if b.indent == indent && matches!(head, "else" | "elif") && !*exhaustive {
                    *exhaustive = head == "else";
                    if !*exhaustive && !tests.is_empty() && tests.len() <= paths::MAX_ALTERNATIVES {
                        let test = &t[1..];
                        let end = test.len().saturating_sub(1).min(MAX_STATEMENT);
                        tests.push(self.predicate(p, &test[..end]));
                    }
                    self.blocks.push(b);
                    return true;
                }
                let mut merged: BTreeMap<String, Vec<(usize, Id)>> = BTreeMap::new();
                let n = arms.len();
                for (i, arm) in arms.drain(..).enumerate() {
                    for (name, id) in arm {
                        merged.entry(name).or_default().push((i, id));
                    }
                }
                let count = n + usize::from(!*exhaustive);
                // If every explicit arm returned, the following statement
                // can only be reached under the implicit else condition.
                let parent = self.blocks.last_mut().unwrap();
                if !*exhaustive
                    && *returns == n
                    && tests.len() == n
                    && matches!(parent.body, Body::Def(_))
                {
                    parent.residual.extend(
                        tests
                            .iter()
                            .cloned()
                            .map(paths::Fact::negate)
                            .take(paths::MAX_FACTS + 1 - parent.residual.len()),
                    );
                }
                let tests: Arc<[paths::Fact]> = std::mem::take(tests).into();
                for (name, definitions) in merged {
                    let fallback = if definitions.len() < count {
                        self.lookup(p, &name)
                    } else {
                        UNKNOWN
                    };
                    let id = if count == tests.len() + 1 && count <= paths::MAX_ALTERNATIVES {
                        let mut ids = vec![fallback; count];
                        for (i, id) in definitions {
                            ids[i] = id;
                        }
                        p.choice(ids, tests.clone())
                    } else {
                        // A loop or oversized branch family retains the sparse
                        // may-set, without claiming pairwise correlations.
                        let mut ids = definitions
                            .into_iter()
                            .map(|(_, id)| id)
                            .collect::<Vec<_>>();
                        if ids.len() < count {
                            ids.push(fallback);
                        }
                        p.join(ids)
                    };
                    self.blocks.last_mut().unwrap().vars.insert(name, id);
                }
            }
        }
        false
    }

    fn header(&mut self, p: &mut Program, t: &[Token<'_>], indent: usize) -> bool {
        let name = code(t, 1);
        if !identifier(name) {
            return false;
        }
        let kind = code(t, 0);
        if matches!(kind, "class" | "label") {
            let body = if kind == "label" {
                Body::Label
            } else {
                Body::Class(name.into())
            };
            self.blocks.push(Block::new(indent, body));
            return true;
        }
        if !matches!(kind, "screen" | "def") {
            return false;
        }
        let constructor = name == "__init__" && matches!(self.scope().body, Body::Class(_));
        let key = match &self.scope().body {
            Body::Class(c) if constructor => c.clone(),
            Body::Class(c) => format!("{c}.{name}"),
            _ if kind == "screen" => format!("screen {name}"),
            _ => name.into(),
        };
        let mut block = Block::new(
            indent,
            if kind == "screen" {
                Body::Screen(key.clone())
            } else {
                Body::Def(key.clone())
            },
        );
        let mut fun = Function::default();
        if code(t, 2) == "(" {
            if let Some(end) = close(t, 2) {
                for a in split(&t[3..end - 1], ",") {
                    let param = code(a, 0);
                    if !identifier(param) || constructor && param == "self" {
                        continue;
                    }
                    let default = if code(a, 1) == "=" {
                        self.expr(p, &a[2..], 0)
                    } else {
                        UNKNOWN
                    };
                    let id = p.node(Value::Parameter(key.clone(), fun.params.len()));
                    if fun.params.is_empty() {
                        fun.invocation = id;
                    }
                    block.vars.insert(param.into(), id);
                    fun.params.push((param.into(), default));
                }
            }
        }
        if let Some(prev) = p.functions.get_mut(&key) {
            prev.ambiguous = true;
        } else {
            p.functions.insert(key, fun);
        }
        self.blocks.push(block);
        true
    }

    fn iteration(&mut self, p: &mut Program, t: &[Token<'_>]) {
        let Some(i) = t.iter().position(|x| x.code == "in") else {
            return;
        };
        let rhs = &t[i + 1..];
        let names = split(&t[1..i], ",");
        if names.len() == 2
            && identifier(code(rhs, 0))
            && code(rhs, 1) == "."
            && code(rhs, 2) == "items"
        {
            let dict = self.lookup(p, rhs[0].code);
            for (part, key) in names.iter().zip([Key::Keys, Key::Values]) {
                let id = p.node(Value::Read(dict, key));
                self.define(p, code(part, 0), id);
            }
        } else if names.len() > 1 {
            let expr = self.expr(p, rhs, 0);
            let row = p.node(Value::Read(expr, Key::Each));
            for (i, name) in names.iter().enumerate() {
                let id = p.node(Value::Read(row, Key::At(i)));
                self.define(p, code(name, 0), id);
            }
        } else if names.len() == 1 {
            let expr = self.expr(p, rhs, 0);
            let id = p.node(Value::Read(expr, Key::Each));
            self.define(p, code(t, 1), id);
        }
    }

    fn assignment(&mut self, p: &mut Program, t: &[Token<'_>]) -> bool {
        let name = code(t, 0);
        if !identifier(name) {
            return false;
        }
        if name == "renpy"
            && code(t, 1) == "."
            && code(t, 2) == "store"
            && code(t, 3) == "."
            && identifier(code(t, 4))
            && code(t, 5) == "="
            && code(t, 6) != "="
        {
            let id = self.expr(p, &t[6..], 0);
            p.globals.entry(t[4].code.into()).or_default().push(id);
            return true;
        }
        if name == "global" {
            let b = self
                .blocks
                .iter_mut()
                .rev()
                .find(|b| !matches!(b.body, Body::Join { .. }))
                .unwrap();
            for a in &t[1..] {
                if identifier(a.code) {
                    b.globals.insert(a.code.into());
                }
            }
            return true;
        }
        if name == "self" && code(t, 1) == "." && identifier(code(t, 2)) && code(t, 3) == "=" {
            if let Body::Def(key) = &self.scope().body {
                let v = self.expr(p, &t[4..], 0);
                // A conditional write to a field is a possible value, not a kill.
                let field = t[2].code;
                let value = if matches!(self.blocks.last().unwrap().body, Body::Join { .. }) {
                    let prev = p
                        .functions
                        .get(key)
                        .and_then(|f| f.fields.get(field))
                        .copied()
                        .unwrap_or(UNKNOWN);
                    p.join(vec![prev, v])
                } else {
                    v
                };
                if let Some(f) = p.functions.get_mut(key) {
                    f.fields.insert(field.into(), value);
                }
            }
            return true;
        }
        if code(t, 1) == "[" && self.append_row(p, t) {
            return true;
        }
        if code(t, 1) == "." && code(t, 2) == "append" && code(t, 3) == "(" {
            if let Some(end) = close(t, 3) {
                let value = self.expr(p, &t[4..end - 1], 0);
                if let Some(prev) = self.local(name) {
                    let a = if let Some(Value::Items(list)) = p.direct(prev) {
                        if list.len() < MAX_FAN {
                            let mut next = list.clone();
                            next.push(value);
                            p.node(Value::Items(next))
                        } else {
                            p.truncated = true;
                            UNKNOWN
                        }
                    } else {
                        let items = p.node(Value::Items(vec![value]));
                        p.join(vec![prev, items])
                    };
                    self.define(p, name, a);
                } else {
                    let items = p.node(Value::Items(vec![value]));
                    p.globals.entry(name.into()).or_default().push(items);
                }
            }
            return true;
        }
        if code(t, 1) == "=" && code(t, 2) != "=" {
            let value = self.expr(p, &t[2..], 0);
            self.define(p, name, value);
            return true;
        }
        if code(t, 2) == "=" && matches!(code(t, 1), "+" | "-" | "*" | "/") {
            let prev = self.lookup(p, name);
            let rhs = self.expr(p, &t[3..], 0);
            let value = if t[1].code == "+" {
                p.node(Value::Concat(vec![prev, rhs]))
            } else {
                p.node(Value::Typed(types::Op::Math(prev, rhs, t[1].code == "/")))
            };
            self.define(p, name, value);
            return true;
        }
        false
    }

    // A conditional append to an initially empty nested list may supply
    // the first visible record. Keep the index, field and row together:
    // a title column does not authorize extracting sibling IDs or paths.
    fn append_row(&self, p: &mut Program, t: &[Token<'_>]) -> bool {
        let [owner, _, index, r, l, key, end, dot, method, open, row @ .., close_paren] = t else {
            return false;
        };
        if [
            r.code,
            l.code,
            end.code,
            dot.code,
            method.code,
            open.code,
            close_paren.code,
        ] != ["]", "[", "]", ".", "append", "(", ")"]
            || !self.scope().globals.contains(owner.code)
            || self.local(owner.code).is_some()
            || !matches!(code(row, 0), "[" | "(")
            || close(row, 0) != Some(row.len())
        {
            return false;
        }
        let (Ok(index), Some(field)) = (index.code.parse::<usize>(), string(*key)) else {
            return false;
        };
        let Some(Value::Items(records)) = p
            .globals
            .get(owner.code)
            .and_then(|defs| defs.first())
            .and_then(|id| p.direct(*id))
        else {
            return false;
        };
        let Some(Value::Fields(fields)) = records.get(index).and_then(|id| p.direct(*id)) else {
            return false;
        };
        let Some((_, list, _)) = fields.iter().rev().find(|(k, _, _)| k == &field) else {
            return false;
        };
        if !matches!(p.direct(*list),Some(Value::Items(items)) if items.is_empty()) {
            return false;
        }
        let guards = self.conditions();
        if guards.is_empty() {
            return false;
        }
        let item = self.expr(p, row, 0);
        let value = p.node(Value::AppendedRow(index, field, item));
        if value != UNKNOWN {
            p.guarded_node(value, guards);
            p.globals.entry(owner.code.into()).or_default().push(value);
        }
        true
    }

    fn display(&self, p: &mut Program, t: &[Token<'_>], dynamic: bool) {
        let t = display_value(t);
        if let Some(id) = self.interpolated(p, t, 0) {
            p.site("text (!t)", id);
        } else if let Some((s, token)) = plain_pair(t) {
            // A translated wrapper can still leave both data values in English.
            let id = p.node(Value::Pattern(
                s,
                Loc {
                    file: self.file.clone(),
                    line: token.line,
                },
            ));
            p.site("text (未标 !t)", id);
        } else if dynamic {
            let id = self.expr(p, t, 0);
            p.site("text", id);
        }
    }

    // Only trace !t in a displayed literal. A subscript, condition or opaque
    // call argument can itself contain brackets without ever being displayed.
    fn interpolated(&self, p: &mut Program, t: &[Token<'_>], depth: usize) -> Option<Id> {
        if depth >= MAX_DEPTH
            || !t
                .iter()
                .any(|x| x.literal().is_some_and(|v| v.contains("!t]")))
        {
            return None;
        }
        let start = usize::from(code(t, 0) == "_");
        if code(t, start) == "(" && close(t, start) == Some(t.len()) {
            return self.interpolated(p, &t[start + 1..t.len() - 1], depth + 1);
        }
        let arms = split(t, "if");
        if arms.len() == 2 {
            let rhs = split(arms[1], "else");
            if rhs.len() != 2 {
                return None;
            }
            let mut ids = vec![];
            for arm in [arms[0], rhs[1]] {
                let id = self
                    .interpolated(p, arm, depth + 1)
                    .unwrap_or_else(|| self.expr(p, arm, 0));
                ids.push(id);
            }
            let test = self.predicate(p, rhs[0]);
            return Some(p.choice(ids, Arc::from([test])));
        }
        if !t.iter().all(|x| x.literal().is_some() || x.code == "+") {
            return None;
        }
        let mut interpolated = Vec::new();
        let mut remainder = false;
        for a in t {
            if let Some(s) = a.literal() {
                if s.len() > MAX_TEXT {
                    continue;
                }
                let escaped = s.replace("[[", "");
                for part in escaped.split('[').skip(1) {
                    if let Some((name, _)) = part.split_once("!t]") {
                        if identifier(name) {
                            interpolated.push(self.lookup(p, name));
                            continue;
                        }
                    }
                    remainder = true;
                }
            }
        }
        if !interpolated.is_empty() {
            if remainder {
                interpolated.push(UNKNOWN);
            }
            return Some(p.join(interpolated));
        }
        None
    }

    fn screen_call(&self, p: &mut Program, name: &str, args: Vec<(Option<String>, Id)>) -> Id {
        let id = p.call(format!("screen {name}"), args);
        let guards = self.conditions();
        if id != UNKNOWN && !guards.is_empty() {
            p.guarded_node(id, guards);
        }
        id
    }
    fn call_sinks(&self, p: &mut Program, t: &[Token<'_>], mut unresolved: usize) {
        for (i, x) in t.iter().enumerate() {
            if i > 0 && code(t, i - 1) == "." {
                continue;
            }
            if matches!(x.code, "Show" | "ShowMenu" | "SetVariable")
                && code(t, i + 1) == "("
                && (code(t, i + 3) == "," || (x.code != "SetVariable" && code(t, i + 3) == ")"))
            {
                if let (Some(name), Some(end)) = (
                    t.get(i + 2)
                        .copied()
                        .and_then(string)
                        .filter(|n| identifier(n)),
                    close(t, i + 1),
                ) {
                    let args = self.args(p, &t[(i + 4).min(end - 1)..end - 1], 0);
                    if x.code == "SetVariable" {
                        p.globals
                            .entry(name)
                            .or_default()
                            .push(argument(&args, "value"));
                    } else {
                        self.screen_call(p, &name, args);
                    }
                }
            }
            if x.code != "renpy" || code(t, i + 1) != "." || code(t, i + 3) != "(" {
                continue;
            }
            let method = code(t, i + 2);
            if !matches!(method, "notify" | "input" | "call_screen" | "show_screen") {
                continue;
            }
            let Some(end) = close(t, i + 3) else { continue };
            let mut args = self.args(p, &t[i + 4..end - 1], 0);
            if method.ends_with("_screen") {
                let Some(name) = t.get(i + 4).copied().and_then(string) else {
                    continue;
                };
                if !identifier(&name) || args.is_empty() {
                    continue;
                }
                args.remove(0);
                if name != "input" {
                    self.screen_call(p, &name, args);
                    continue;
                }
            }
            if method == "notify" || unresolved > 0 {
                let key = if method == "notify" {
                    "message"
                } else {
                    "prompt"
                };
                let id = args
                    .iter()
                    .find(|(k, _)| k.is_none() || k.as_deref() == Some(key))
                    .map_or(UNKNOWN, |a| a.1);
                p.site(
                    if method == "notify" {
                        "renpy.notify"
                    } else {
                        "renpy.input"
                    },
                    id,
                );
                if method != "notify" {
                    unresolved = unresolved.saturating_sub(1);
                }
            }
        }
        for _ in 0..unresolved {
            p.site("显示", UNKNOWN);
        }
    }

    pub(in crate::extract) fn statement(
        &mut self,
        p: &mut Program,
        indent: usize,
        t: &[Token<'_>],
        parent: Scope,
        mut missing: usize,
    ) {
        if self.skip_below.is_some_and(|n| indent > n) {
            p.skipped += missing;
            return;
        }
        self.skip_below = None;
        let head = t[0].code;
        if self.leave(p, indent, t) {
            return;
        }
        if head == "python" && code(t, 1) == "in" {
            self.skip_below = Some(indent);
            return;
        }
        if self.blocks.len() >= MAX_DEPTH
            || t.len() > MAX_STATEMENT
            || p.values.len() >= MAX_NODES
            || p.used >= 96 << 20
        {
            p.truncated = true;
            p.skipped += missing;
            self.skip_below = Some(indent);
            return;
        }
        if t.last().unwrap().code == ":" {
            let body = &t[..t.len() - 1];
            if self.header(p, body, indent) {
                return;
            }
            if matches!(head, "if" | "while" | "for") {
                let tests = if head == "if" {
                    vec![self.predicate(p, &body[1..])]
                } else {
                    vec![]
                };
                self.blocks.push(Block::new(
                    indent,
                    Body::Join {
                        tests,
                        arms: vec![],
                        exhaustive: false,
                        returns: 0,
                    },
                ));
                if head == "for" {
                    self.iteration(p, body);
                }
            }
        }
        let first_site = p.sites.len();
        let v = if matches!(head, "$" | "default" | "define") {
            &t[1..]
        } else {
            t
        };
        if !self.assignment(p, v) {
            let a = code(v, 0);
            if a == "return" {
                if let Body::Def(key) = &self.scope().body {
                    let mut id = self.expr(p, &v[1..], 0);
                    let guards = self.conditions();
                    if !guards.is_empty() {
                        id = p.node(Value::Phi(vec![id]));
                        if id != UNKNOWN {
                            p.guarded_node(id, guards);
                        }
                    }
                    if let Some(f) = p.functions.get_mut(key) {
                        f.results.push(id);
                    }
                    if let Body::Join { arms, returns, .. } =
                        &mut self.blocks.last_mut().unwrap().body
                    {
                        if *returns == arms.len() {
                            *returns += 1;
                        }
                    }
                }
            } else if matches!(a, "use") || matches!(a, "call" | "show") && code(v, 1) == "screen" {
                let start = if a == "use" { 1 } else { 2 };
                let name = code(v, start);
                if identifier(name) {
                    let args = if code(v, start + 1) == "(" {
                        close(v, start + 1)
                            .map_or_else(Vec::new, |end| self.args(p, &v[start + 2..end - 1], 0))
                    } else {
                        vec![]
                    };
                    if name == "input" && missing > 0 {
                        p.site("input", argument(&args, "prompt"));
                        missing -= 1;
                    }
                    let id = self.screen_call(p, name, args);
                    if a == "use" && id != UNKNOWN {
                        if let Some(owner) = self.screen_name() {
                            p.used += owner.len() + 32;
                            p.uses.entry(owner.into()).or_default().push(id);
                        }
                    }
                }
            } else if identifier(a)
                && code(v, 1) == "("
                && !matches!(a, "if" | "while" | "elif" | "text" | "textbutton")
            {
                self.expr(p, v, 0);
            }
        }
        if parent != Scope::MarkedOnly {
            if matches!(head, "text" | "textbutton") {
                self.display(p, &t[1..], missing > 0);
                missing = missing.saturating_sub(1);
            } else if matches!(head, "show" | "scene") {
                if code(t, 1) == "text" {
                    self.display(p, &t[2..], missing > 0);
                    missing = missing.saturating_sub(1);
                } else if missing > 0
                    && code(t, 1) == "expression"
                    && code(t, 2) == "Text"
                    && code(t, 3) == "("
                {
                    if let Some(end) = close(t, 3) {
                        let args = self.args(p, &t[4..end - 1], 0);
                        p.site("Text", argument(&args, "text"));
                        missing -= 1;
                    }
                }
            }
        }
        // A tooltip is data until a GetTooltip() result reaches a display site.
        if parent == Scope::Screen {
            if let Some(owner) = self.screen_name() {
                let start = match head {
                    "tooltip" if code(t, 1) != "=" => Some(1),
                    "button" | "textbutton" | "imagebutton" | "hotspot" => {
                        let mut i = 1;
                        while i < t.len() && code(t, i) != "tooltip" {
                            i = if matches!(code(t, i), "(" | "[" | "{") {
                                close(t, i).unwrap_or(t.len())
                            } else {
                                i + 1
                            };
                        }
                        (i < t.len()).then_some(i + 1)
                    }
                    _ => None,
                };
                if let Some(start) = start {
                    let mut id = self.expr(p, display_value(&t[start..]), 0);
                    let guards = self.conditions();
                    if id != UNKNOWN && !guards.is_empty() {
                        // A shared parameter can feed multiple tooltips under different guards.
                        id = p.node(Value::Phi(vec![id]));
                        if id != UNKNOWN {
                            p.guarded_node(id, guards);
                        }
                    }
                    p.used += owner.len() + 32;
                    p.tips.entry(owner.into()).or_default().push(id);
                }
            }
        }
        self.call_sinks(p, t, missing);
        if first_site < p.sites.len() {
            let guards = self.conditions();
            if !guards.is_empty() {
                for index in first_site..p.sites.len() {
                    p.used += 32 + std::mem::size_of_val(guards.as_slice());
                    p.paths.sites.insert(index, guards.clone());
                }
            }
        }
    }
}
fn argument(args: &[(Option<String>, Id)], key: &str) -> Id {
    args.iter()
        .find(|(k, _)| k.is_none() || k.as_deref() == Some(key))
        .map_or(UNKNOWN, |a| a.1)
}
fn display_value<'a, 'b>(t: &'b [Token<'a>]) -> &'b [Token<'a>] {
    let mut i = 0;
    while i < t.len() {
        match t[i].code {
            "(" | "[" | "{" => {
                i = close(t, i).unwrap_or(t.len());
                continue;
            }
            ":" => break,
            "color" | "font" | "size" | "id" | "style" | "action" | "at" | "as" | "with"
            | "zorder" | "onlayer" | "behind" | "align" | "xalign" | "yalign" | "xpos" | "ypos"
            | "outlines" | "bold" | "italic" | "slow_cps" | "style_prefix" | "text_align"
            | "sensitive" | "tooltip" | "maxwidth" | "xmaximum" | "ymaximum" | "xsize"
            | "ysize" | "hovered" | "unhovered" | "xycenter" | "xcenter" | "ycenter" | "offset"
            | "xoffset" | "yoffset" | "text_font" | "text_size" | "text_color" | "alt"
                if i > 0 && !matches!(t[i - 1].code, "." | "+" | "if" | "else") =>
            {
                break
            }
            _ => (),
        }
        i += 1;
    }
    &t[..i]
}

// Only classify unmarked pairs with a colon separator: common HUD number
// fractions and player-name substitutions are not translation candidates.
fn plain_pair<'a>(t: &[Token<'a>]) -> Option<(String, Token<'a>)> {
    let token = match t {
        [x] => *x,
        [mark, l, x, r] if mark.code == "_" && l.code == "(" && r.code == ")" => *x,
        _ => return None,
    };
    if !token.literal()?.trim_start().starts_with('[') {
        return None;
    }
    let s = string(token)?;
    let (left, right) = s.split_once([':', '：'])?;
    for value in [left, right] {
        if !identifier(value.trim().strip_prefix('[')?.strip_suffix(']')?) {
            return None;
        }
    }
    Some((s, token))
}
