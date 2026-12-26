//! Small abstract domain for display diagnostics. It never executes expressions,
//! changes extraction or authorizes a patch rewrite.
use super::*;
use std::collections::BTreeSet;

pub(super) enum Op {
    Int,
    Real,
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
    active: HashMap<String, Domain>,
    memo: HashMap<String, Domain>,
}

impl<'a> Engine<'a> {
    pub fn new(p: &'a Program) -> Self {
        Self {
            p,
            fuel: 0,
            budget: MAX_STEPS,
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
        let Some(v) = p.values.get(id) else {
            return Domain::unknown();
        };
        match v {
            Value::Name(name, id) if !p.audit.writes.contains(name) => self.eval(*id, next, keys),
            Value::Global(name) => self.global(name, next, keys),
            Value::Phi(ids) => self.union(ids, next, keys),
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
                if name == "range" && keys == [Key::Each] && !p.functions.contains_key(name) =>
            {
                Domain::atom(INT)
            }
            _ if !keys.is_empty() => Domain::unknown(),
            Value::Unknown if p.paths.constants.contains_key(&id) => Domain::atom(BOOL),
            Value::Text(s, _) | Value::Pattern(s, _) => Domain::literal(s),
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
                    "int" | "len" => Domain::atom(INT),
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
            _ => Domain::unknown(),
        }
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
        let mut d = self.union(values, 0, &[]);
        self.budget -= limit - self.fuel;
        if self.fuel == 0 || self.p.truncated {
            d.bits |= OPAQUE;
        }
        let numeric = d.only(NUM | NUM_TEXT);
        let plain = !template || bare_template(source);
        let prose = d.words.iter().any(|x| x.chars().any(char::is_alphabetic));
        let (kind, reason) = if numeric && plain {
            ("skip", "显示值仅含数字、符号或样式，原始译表不变")
        } else if prose {
            ("risk", "可能显示运行时文字，请核对实际查找和译文")
        } else if numeric {
            ("review", "数字与文案共用模板，保留外层文字")
        } else {
            ("review", "无法证明所有路径都只显示无需翻译的值")
        };
        let value_type = if !d.words.is_empty() {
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
        let origin = if numeric {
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
                .filter(|s| !s.trim().is_empty())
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
