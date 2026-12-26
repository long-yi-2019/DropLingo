//! Small abstract domain for display diagnostics. It never executes expressions,
//! changes extraction or authorizes a patch rewrite.
use super::*;
use std::collections::BTreeSet;

pub(super) enum Op {
    Int,
    Real,
    Input,
    None,
    DynamicCount,
    Strip(Id),
    MapGet(Id, Id),
    DefaultValue(Id, Id),
    Math(Id, Id, bool),
    Format(String, Vec<Id>),
}
impl Unit {
    pub(super) fn numeric_expr(
        &self,
        p: &mut Program,
        t: &[Token<'_>],
        depth: usize,
    ) -> Option<Op> {
        let digit = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        let t = if matches!(code(t, 0), "+" | "-") {
            &t[1..]
        } else {
            t
        };
        if t.len() == 1 && digit(t[0].code) {
            return Some(Op::Int);
        }
        if ((t.len() == 3 && digit(t[0].code)) || t.len() == 2)
            && code(t, t.len() - 2) == "."
            && digit(t.last()?.code)
        {
            return Some(Op::Real);
        }
        // Do not infer a result from an operand inside a call, condition or subscript.
        let mut op = None;
        let mut i = 0;
        while i < t.len() {
            match t[i].code {
                "(" | "[" | "{" => {
                    i = close(t, i)?;
                    continue;
                }
                "if" | "else" | "+" | "%" | "and" | "or" | "=" | "<" | ">" => return None,
                "-" | "*" | "/" if i > 0 && i + 1 < t.len() => op = Some(i),
                _ => (),
            }
            i += 1;
        }
        let i = op?;
        let a = self.expr(p, &t[..i], depth);
        let b = self.expr(p, &t[i + 1..], depth);
        Some(Op::Math(a, b, t[i].code == "/"))
    }
}

// The empty set is bottom, distinct from an opaque value. Text alternatives
// survive joins with numbers and unknowns so a possible message stays visible.
const INT: u8 = 1;
const REAL: u8 = 2;
const BOOL: u8 = 4;
const OPAQUE: u8 = 8;
const NUM_TEXT: u8 = 16;
const USER: u8 = 32;
const NUM: u8 = INT | REAL;
const LIMIT: usize = 16;
#[derive(Default, Clone, PartialEq, Eq)]
struct Domain {
    bits: u8,
    words: BTreeSet<String>,
}
impl Domain {
    fn atom(bits: u8) -> Self {
        Self {
            bits,
            ..Self::default()
        }
    }
    fn unknown() -> Self {
        Self::atom(OPAQUE)
    }
    fn literal(s: &str) -> Self {
        let mut d = Self::default();
        if s.len() > 512 {
            d.bits = OPAQUE;
        }
        d.words.insert(s.chars().take(256).collect());
        d
    }
    fn bottom(&self) -> bool {
        self.bits == 0 && self.words.is_empty()
    }
    fn only(&self, mask: u8) -> bool {
        self.bits != 0 && self.bits & !mask == 0 && self.words.is_empty()
    }
    fn join(&mut self, other: Self) {
        self.bits |= other.bits;
        for s in other.words {
            if self.words.len() >= LIMIT {
                self.bits |= OPAQUE;
                break;
            }
            self.words.insert(s);
        }
    }
    fn calculate(mut self, other: Self, division: bool) -> Self {
        if self.bottom() || other.bottom() {
            return Self::default();
        }
        if self.only(NUM) && other.only(NUM) {
            return Self::atom(if division || (self.bits | other.bits) & REAL != 0 {
                REAL
            } else {
                INT
            });
        }
        self.join(other);
        self.bits |= OPAQUE;
        self
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub file: String,
    pub line: usize,
    pub source: String,
    pub kind: &'static str,
    pub value_type: &'static str,
    pub origin: &'static str,
    pub reason: &'static str,
    pub candidates: Vec<String>,
}

pub(super) struct Engine<'a> {
    p: &'a Program,
    fuel: usize,
    budget: usize,
    pub guards: Vec<paths::Fact>,
    pub names: Vec<Option<String>>,
    pub screen: Option<&'a str>,
    active: HashMap<String, Domain>,
    memo: HashMap<String, Domain>,
}

impl<'a> Engine<'a> {
    pub fn new(p: &'a Program) -> Self {
        Self {
            p,
            fuel: 0,
            budget: MAX_STEPS,
            guards: vec![],
            names: vec![],
            screen: None,
            active: HashMap::new(),
            memo: HashMap::new(),
        }
    }
    fn global(&mut self, name: &str, depth: usize, keys: &[Key]) -> Domain {
        let Some(ids) = self.p.globals.get(name) else {
            return Domain::unknown();
        };
        if ids.len() > MAX_FAN || self.p.audit.writes.contains(name) {
            return Domain::unknown();
        }
        if !keys.is_empty() {
            return self.union(ids, depth, keys);
        }
        if let Some(value) = self.active.get(name).or_else(|| self.memo.get(name)) {
            return value.clone();
        }
        // Find the least stable approximation of a recurrence such as n += 1.
        // Iterate only demanded globals. Never cache under an outer tentative value.
        let mut prev = Domain::default();
        for _ in 0..6 {
            self.active.insert(name.into(), prev.clone());
            let mut next = self.union(ids, depth, keys);
            self.active.remove(name);
            // Only recognize a literal fallback under "if not <player input>".
            if next.bits == USER
                && next.words.len() == 1
                && ids.iter().any(|id| self.is_default(*id, &next.words))
            {
                next.words.clear();
            }
            next.join(prev.clone());
            if next == prev {
                if next.bottom() {
                    return Domain::unknown();
                }
                if self.active.is_empty() && self.memo.len() < 128 {
                    self.memo.insert(name.into(), next.clone());
                }
                return next;
            }
            prev = next;
        }
        Domain::unknown()
    }
    fn union(&mut self, ids: &[Id], depth: usize, keys: &[Key]) -> Domain {
        if ids.is_empty() || ids.len() > MAX_FAN {
            return Domain::unknown();
        }
        let mut out = Domain::default();
        for &id in ids {
            if self.fuel == 0 {
                return Domain::unknown();
            }
            out.join(self.eval(id, depth, keys));
        }
        out
    }
    fn eval(&mut self, id: Id, depth: usize, keys: &[Key]) -> Domain {
        if depth >= MAX_DEPTH || self.fuel == 0 {
            return Domain::unknown();
        }
        self.fuel -= 1;
        let next = depth + 1;
        let p = self.p;
        // A global summary already joins all writes, including loop bodies.
        // Local use-before-update sites need a conservative backedge.
        if self.active.is_empty() && p.audit.stale.contains(&id) {
            return Domain::unknown();
        }
        let Some(v) = p.values.get(id) else {
            return Domain::unknown();
        };
        match v {
            Value::Name(name, inner) if !p.audit.writes.contains(name) => {
                if keys.is_empty()
                    && matches!(p.values.get(*inner), Some(Value::Typed(Op::DynamicCount)))
                    && self.guards.iter().any(|g| {
                        g.symbol == id
                            && matches!(g.test, paths::Test::PositiveNumber)
                            && g.positive
                    })
                {
                    return Domain::atom(NUM);
                }
                self.eval(*inner, next, keys)
            }
            Value::Global(name) => self.global(name, next, keys),
            Value::Phi(ids) if p.paths.joins.contains_key(&id) => {
                let tests = &p.paths.joins[&id];
                let mut out = Domain::default();
                for (i, v) in ids.iter().enumerate() {
                    let mut constraints = paths::Conditions::default();
                    if self
                        .guards
                        .iter()
                        .cloned()
                        .chain(paths::arm(tests, i))
                        .any(|g| constraints.add(g) == Ok(false))
                    {
                        continue;
                    }
                    out.join(self.eval(*v, next, keys));
                }
                if out.bottom() {
                    // Bottom propagates on the first round of a recurrence.
                    return if self.active.is_empty() {
                        Domain::unknown()
                    } else {
                        out
                    };
                }
                if out.bits == USER
                    && out.words.len() == 1
                    && ids.iter().any(|id| self.is_default(*id, &out.words))
                {
                    out.words.clear()
                }
                out
            }
            Value::Phi(ids) => self.union(ids, next, keys),
            Value::Parameter(name, slot) => self.argument(name, *slot, next, keys),
            Value::Read(base, key) => {
                let mut more = keys.to_vec();
                more.push(key.clone());
                self.eval(*base, next, &more)
            }
            Value::Items(ids) => match keys.split_last() {
                Some((Key::At(i), tail)) if *i < ids.len() => self.eval(ids[*i], next, tail),
                Some((Key::Each, tail)) => self.union(ids, next, tail),
                _ => Domain::unknown(),
            },
            Value::Fields(fields) if !p.audit.open_fields.contains(&id) => {
                if let Some((Key::Values, tail)) = keys.split_last() {
                    if fields.len() > MAX_FAN {
                        return Domain::unknown();
                    }
                    if fields.is_empty() {
                        return Domain::default();
                    }
                    return self.union(
                        &fields.iter().map(|(_, id, _)| *id).collect::<Vec<_>>(),
                        next,
                        tail,
                    );
                }
                let Some((Key::Field(k), tail)) = keys.split_last() else {
                    return Domain::unknown();
                };
                if fields.len() > self.fuel {
                    self.fuel = 0;
                    return Domain::unknown();
                }
                self.fuel -= fields.len();
                fields
                    .iter()
                    .rev()
                    .find(|(s, _, _)| s == k)
                    .map_or_else(Domain::unknown, |(_, v, _)| self.eval(*v, next, tail))
            }
            Value::Call(name, _)
                if name == "range"
                    && keys == [Key::Each]
                    && !p.functions.contains_key(name)
                    && !p.globals.contains_key(name) =>
            {
                Domain::atom(INT)
            }
            _ if !keys.is_empty() => Domain::unknown(),
            Value::Unknown if p.paths.constants.contains_key(&id) => Domain::atom(BOOL),
            Value::Text(s, _) | Value::Pattern(s, _) => Domain::literal(s),
            Value::Typed(Op::Input) => Domain::atom(USER),
            Value::Typed(Op::Strip(inner)) | Value::Transform(_, inner) => {
                let d = self.eval(*inner, next, &[]);
                if d.only(USER) {
                    d
                } else {
                    Domain::unknown()
                }
            }
            Value::Typed(Op::DefaultValue(base, fallback)) => {
                // Keep provenance when looking up an absent key. A later
                // mutation or unpack of an open dictionary invalidates it.
                let base_domain = self.eval(*base, next, &[Key::Values]);
                if base_domain.bits & OPAQUE != 0 {
                    Domain::unknown()
                } else {
                    self.eval(*fallback, next, &[])
                }
            }
            Value::Typed(Op::MapGet(base, fallback)) => {
                let mut d = self.eval(*base, next, &[Key::Values]);
                d.join(self.eval(*fallback, next, &[]));
                d
            }
            Value::Typed(Op::Int) => Domain::atom(INT),
            Value::Typed(Op::Real) => Domain::atom(REAL),
            Value::Typed(Op::Math(a, b, div)) => self
                .eval(*a, next, &[])
                .calculate(self.eval(*b, next, &[]), *div),
            Value::Typed(Op::Format(template, args)) => {
                let val = self.union(args, next, &[]);
                if val.only(NUM | NUM_TEXT) && bare_format(template) {
                    Domain::atom(NUM_TEXT)
                } else {
                    Domain::literal(template)
                }
            }
            Value::Concat(ids) if !ids.is_empty() => {
                let mut value = self.eval(ids[0], next, &[]);
                for &id in &ids[1..] {
                    if self.fuel == 0 {
                        return Domain::unknown();
                    }
                    value = value.calculate(self.eval(id, next, &[]), false);
                }
                value
            }
            Value::Call(name, args)
                if !p.functions.contains_key(name) && !p.globals.contains_key(name) =>
            {
                match name.as_str() {
                    "int" | "len" | "random.randint" | "math.ceil" | "math.floor" => {
                        Domain::atom(INT)
                    }
                    "min" | "max" if args.len() >= 2 && args.len() <= MAX_FAN => self.union(
                        &args.iter().map(|(_, id)| *id).collect::<Vec<_>>(),
                        next,
                        &[],
                    ),
                    "Character" if !args.is_empty() => {
                        let input = args[0].1;
                        if let Some(Value::Text(s, _)) = p.direct(input) {
                            if let Some(n) = s
                                .strip_prefix('[')
                                .and_then(|s| s.strip_suffix(']'))
                                .filter(|s| identifier(s))
                            {
                                return self.global(n, next, &[]);
                            }
                        }
                        self.eval(input, next, &[])
                    }
                    "float" => Domain::atom(REAL),
                    "bool" => Domain::atom(BOOL),
                    "str" if args.len() == 1 => {
                        let inner = self.eval(args[0].1, next, &[]);
                        if inner.only(NUM) {
                            Domain::atom(NUM_TEXT)
                        } else {
                            inner
                        }
                    }
                    _ => Domain::unknown(),
                }
            }
            Value::Call(name, _) => {
                if let Some(f) = p
                    .functions
                    .get(name)
                    .filter(|f| !f.ambiguous && f.params.is_empty() && f.results.len() == 1)
                {
                    return self.union(&f.results, next, &[]);
                }
                Domain::unknown()
            }
            _ => Domain::unknown(),
        }
    }
    // Screen actions can supply keyword arguments even without a formal
    // parameter list. Never use a numeric global as proof for these overrides.
    fn display_name(&mut self, name: &str) -> Domain {
        let mut result = self.global(name, 0, &[]);
        let Some(calls) = self.screen.and_then(|key| self.p.calls.get(key)) else {
            return result;
        };
        for &id in calls {
            let Value::Call(_, args) = &self.p.values[id] else {
                return Domain::unknown();
            };
            if args.len() >= self.fuel {
                self.fuel = 0;
                return Domain::unknown();
            }
            self.fuel -= args.len() + 1;
            for (key, id) in args {
                if key.as_deref() == Some(name) {
                    result.join(self.eval(*id, 0, &[]))
                }
            }
        }
        result
    }
    pub fn explain(
        &mut self,
        file: &str,
        line: usize,
        source: &str,
        values: &[Id],
        template: bool,
    ) -> Finding {
        let limit = self.budget.min(16384);
        self.fuel = limit;
        self.memo.clear();
        let mut d = Domain::default();
        let names = std::mem::take(&mut self.names);
        for (i, id) in values.iter().enumerate() {
            d.join(if let Some(Some(n)) = names.get(i) {
                self.display_name(n)
            } else {
                self.eval(*id, 0, &[])
            });
        }
        self.budget -= limit - self.fuel;
        if self.fuel == 0 || self.p.truncated {
            d.bits |= OPAQUE;
        }
        let player = d.only(USER);
        let numeric =
            d.bits != 0 && d.bits & !(NUM | NUM_TEXT) == 0 && d.words.iter().all(|s| bare(s));
        let enumeration = enumeration(&d.words) && d.bits == 0;
        let plain = !template || bare_template(source);
        let prose = d.words.iter().any(|x| has_words(x));
        let (kind, reason) = if player && plain {
            ("skip", "保留玩家填写的值及空输入时的默认名")
        } else if enumeration {
            ("review", "存在有限的等级或状态代号，保留核对")
        } else if numeric && plain {
            ("skip", "显示值仅含数字、符号或样式，原始译表不变")
        } else if prose && d.bits & NUM != 0 {
            (
                "risk",
                "部分路径返回数值，另有路径可能显示文字，请核对非数值分支",
            )
        } else if prose && d.words.iter().any(|s| s.contains("{color=")) {
            (
                "risk",
                "候选文字含样式标签，请核对带标签的完整值能否查到译文",
            )
        } else if prose && d.words.iter().any(|s| s.contains("%d") || s.contains("%s")) {
            (
                "risk",
                "格式化后的每种结果可能单独查表，请核对不同参数下的文字",
            )
        } else if prose {
            ("risk", "可能显示运行时文字，请核对实际查找和译文")
        } else if numeric {
            ("review", "数字与文案共用模板，保留外层文字")
        } else {
            ("review", "无法证明所有路径都只显示无需翻译的值")
        };
        let value_type = if player {
            "玩家输入"
        } else if enumeration {
            "有限枚举"
        } else if numeric && !d.words.is_empty() {
            "带符号数值"
        } else if prose && d.bits & NUM != 0 {
            "数值或文字"
        } else if !d.words.is_empty() {
            if d.bits != 0 {
                "联合类型"
            } else if d.words.len() > 1 {
                "有限字符串集合"
            } else {
                "字符串"
            }
        } else if d.only(BOOL) {
            "布尔值"
        } else if d.only(INT) {
            "整数"
        } else if d.only(REAL) {
            "浮点数"
        } else if d.only(NUM_TEXT) {
            "数值字符串"
        } else if numeric {
            "数值"
        } else {
            "未知"
        };
        let origin = if player {
            "玩家输入框"
        } else if numeric && d.only(NUM_TEXT) {
            "数值转换或格式化"
        } else if numeric && !self.guards.is_empty() {
            "分支条件与数值定义"
        } else if numeric {
            "数值定义或算术运算"
        } else if !d.words.is_empty() {
            "脚本常量或格式化模板"
        } else {
            "运行时表达式"
        };
        Finding {
            file: file.into(),
            line,
            source: source.chars().take(256).collect(),
            kind,
            value_type,
            origin,
            reason,
            candidates: d
                .words
                .into_iter()
                .filter(|s| !bare(s) && (has_words(s) || enumeration))
                .collect(),
        }
    }
}
fn bare_format(s: &str) -> bool {
    let s = s.trim();
    let s = s
        .strip_prefix('[')
        .and_then(|v| v.strip_suffix(']'))
        .unwrap_or(s);
    s.strip_prefix('{')
        .and_then(|v| v.strip_suffix('}'))
        .is_some_and(|v| v.is_empty() || identifier(v))
}
fn bare_template(s: &str) -> bool {
    let Ok(ranges) = crate::control_ranges(s) else {
        return false;
    };
    let mut start = 0;
    for r in ranges {
        if !bare(&s[start..r.start]) {
            return false;
        }
        let control = &s[r.clone()];
        if control.starts_with('{')
            && !matches!(
                control[1..].split(['=', '}']).next(),
                Some("size" | "color" | "b" | "i" | "image" | "/size" | "/color" | "/b" | "/i")
            )
        {
            return false;
        }
        start = r.end;
    }
    bare(&s[start..])
}
fn bare(s: &str) -> bool {
    s.chars()
        .all(|c| c.is_whitespace() || c.is_ascii_digit() || "/+-%.:,()[]".contains(c))
}

// Short isolated letter codes can be useful clues, not a license to
// suppress a label. Words like MISS and NEW remain translation candidates.
pub(super) fn enumeration(words: &BTreeSet<String>) -> bool {
    words.len() > 1
        && words
            .iter()
            .all(|s| (s.len() == 1 && s.as_bytes()[0].is_ascii_uppercase()) || s == "N/A")
}
fn has_words(s: &str) -> bool {
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match c {
            '%' if chars.clone().next().is_some_and(|c| "dsfi%".contains(c)) => {
                chars.next();
            }
            '[' | '{' => {
                let end = if c == '[' { ']' } else { '}' };
                let _ = chars.by_ref().find(|x| *x == end);
            }
            c if c.is_alphabetic() => return true,
            _ => (),
        }
    }
    false
}
impl Engine<'_> {
    fn is_input(&self, id: Id) -> bool {
        match self.p.direct(id) {
            Some(Value::Typed(Op::Input)) => true,
            Some(Value::Typed(Op::Strip(inner))) => {
                matches!(self.p.direct(*inner), Some(Value::Typed(Op::Input)))
            }
            _ => false,
        }
    }
    fn is_default(&self, id: Id, words: &BTreeSet<String>) -> bool {
        matches!(self.p.direct(id),Some(Value::Text(s,_)) if words.contains(s) && s.len()<=64 && !s.chars().any(char::is_whitespace))
            && self.p.paths.nodes.get(&id).is_some_and(|facts| {
                facts.iter().any(|f| {
                    matches!(f.test, paths::Test::Truth) && !f.positive && self.is_input(f.symbol)
                })
            })
    }
    // Resolve all arguments of one screen invocation together. A guard on
    // another parameter can rule out a call, never just the matching argument.
    fn argument(&mut self, name: &str, slot: usize, depth: usize, keys: &[Key]) -> Domain {
        let p = self.p;
        let Some(f) = p.functions.get(name) else {
            return Domain::unknown();
        };
        let Some(calls) = p.calls.get(name) else {
            return Domain::unknown();
        };
        if f.ambiguous || calls.len() > MAX_FAN || p.audit.unbound.contains(name) {
            return Domain::unknown();
        }
        let mut out = Domain::default();
        for &call in calls {
            let Value::Call(_, args) = &p.values[call] else {
                return Domain::unknown();
            };
            let work = (args.len() + 1) * (self.guards.len() + 1);
            if work > self.fuel {
                self.fuel = 0;
                return Domain::unknown();
            }
            self.fuel -= work;
            let arg = |idx: usize| {
                let (param, default) = &f.params[idx];
                args.iter()
                    .find(|(n, _)| n.as_deref() == Some(param))
                    .or_else(|| args.get(idx).filter(|(n, _)| n.is_none()))
                    .map_or(*default, |a| a.1)
            };
            if self.guards.iter().any(|g| {
                let Some(Value::Parameter(owner, idx)) = p.direct(g.symbol) else {
                    return false;
                };
                if owner != name || *idx >= f.params.len() {
                    return false;
                }
                match (&g.test, p.direct(arg(*idx))) {
                    (paths::Test::Equals(s), Some(Value::Text(value, _))) => {
                        (value == s.as_ref()) != g.positive
                    }
                    (paths::Test::Equals(_), Some(Value::Typed(Op::None))) => g.positive,
                    _ => false,
                }
            }) {
                continue;
            }
            out.join(self.eval(arg(slot), depth, keys));
        }
        if out.bottom() {
            return Domain::unknown();
        }
        out
    }
}
