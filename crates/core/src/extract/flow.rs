//! Demand-driven string analysis. The builder creates definitions and explicit
//! merge edges; the resolver walks only the values consumed by display sites.
//! No imports, object construction, Python evaluation, or game-specific names.
mod build;
mod expr;
mod paths;
mod render;
mod resolve;
use render::Transform;
pub mod state;
mod types;

use super::{
    lexer::{self, Token},
    Scope,
};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    sync::Arc,
};

#[derive(Default, Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub sites: usize,
    pub resolved: usize,
    pub partial: usize,
    pub unknown: usize,
    pub added: usize,
    pub truncated: bool,
    pub examples: Vec<Example>,
    #[serde(skip)]
    analysis: state::Analysis,
    #[serde(skip)]
    display_keys: BTreeSet<String>,
}

impl Report {
    /// Final dynamic keys, including duplicates of static script entries.
    /// Presentation examples are sampled, this index is not.
    pub fn display_keys(&self) -> impl Iterator<Item = &str> {
        self.display_keys.iter().map(String::as_str)
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Example {
    pub file: String,
    pub line: usize,
    pub source: String,
    pub kind: &'static str,
    pub path: Vec<String>,
}

type Id = usize;
const UNKNOWN: Id = 0;
const MAX_DEPTH: usize = 32;
const MAX_TEXT: usize = 8192;
const MAX_NODES: usize = 1_000_000;
const MAX_SITES: usize = 350_000;
const MAX_STEPS: usize = 4_000_000;
const MAX_FAN: usize = 1024;
const MAX_PATH: usize = 12;
const MAX_STATEMENT: usize = 4096;

#[derive(Clone)]
struct Loc {
    file: Arc<str>,
    line: usize,
}
enum Value {
    Unknown,
    Typed(types::Op),
    Text(String, Loc),
    Pattern(String, Loc),
    Global(String),
    Name(String, Id),
    Phi(Vec<Id>),
    Parameter(String, usize),
    Call(String, Vec<(Option<String>, Id)>),
    Items(Vec<Id>),
    Fields(Vec<(String, Id, Id)>),
    Read(Id, Key),
    Concat(Vec<Id>),
    Transform(Transform, Id),
    Tooltip(String),
    AppendedRow(usize, String, Id),
}
#[derive(Clone, PartialEq, Eq)]
enum Key {
    Field(String),
    Each,
    At(usize),
    FromEnd(usize),
    Keys,
    Values,
}
#[derive(Default)]
struct Function {
    invocation: Id,
    params: Vec<(String, Id)>,
    results: Vec<Id>,
    fields: HashMap<String, Id>,
    ambiguous: bool,
}
#[derive(Default)]
pub(crate) struct Program {
    audit: state::Audit,
    paths: paths::Index,
    values: Vec<Value>,
    functions: HashMap<String, Function>,
    calls: HashMap<String, Vec<Id>>,
    tips: HashMap<String, Vec<Id>>,
    uses: HashMap<String, Vec<Id>>,
    globals: HashMap<String, Vec<Id>>,
    sites: Vec<(&'static str, Id)>,
    skipped: usize,
    truncated: bool,
    used: usize,
}
impl Program {
    pub(in crate::extract) fn site_count(&self) -> usize {
        self.sites.len()
    }
    fn node(&mut self, v: Value) -> Id {
        if self.values.is_empty() {
            self.values.push(Value::Unknown);
        }
        if self.values.len() >= MAX_NODES || self.used >= 96 << 20 {
            self.truncated = true;
            return UNKNOWN;
        }
        self.used += std::mem::size_of::<Value>()
            + match &v {
                Value::Typed(types::Op::Format(s, args)) => s.len() + args.len() * 8,
                Value::Text(s, _)
                | Value::Pattern(s, _)
                | Value::Name(s, _)
                | Value::Parameter(s, _)
                | Value::AppendedRow(_, s, _)
                | Value::Tooltip(s)
                | Value::Global(s) => s.len(),
                Value::Read(_, Key::Field(k)) => k.len(),
                Value::Phi(l) | Value::Items(l) | Value::Concat(l) => 8 * l.len(),
                Value::Call(name, l) => {
                    name.len()
                        + l.iter()
                            .map(|(k, _)| 32 + k.as_ref().map_or(0, String::len))
                            .sum::<usize>()
                }
                Value::Fields(l) => l.iter().map(|(k, _, _)| 40 + k.len()).sum(),
                _ => 0,
            };
        self.values.push(v);
        self.values.len() - 1
    }
    fn site(&mut self, sink: &'static str, id: Id) {
        if self.sites.len() >= MAX_SITES {
            self.skipped += 1;
            self.truncated = true;
        } else {
            self.sites.push((sink, id));
        }
    }
    fn direct(&self, mut id: Id) -> Option<&Value> {
        for _ in 0..MAX_DEPTH {
            match self.values.get(id)? {
                Value::Name(_, inner) => id = *inner,
                value => return Some(value),
            }
        }
        None
    }
    fn join(&mut self, mut ids: Vec<Id>) -> Id {
        ids.dedup();
        match ids.as_slice() {
            [] => UNKNOWN,
            [i] => *i,
            _ => self.node(Value::Phi(ids)),
        }
    }
    fn call(&mut self, name: String, args: Vec<(Option<String>, Id)>) -> Id {
        let id = self.node(Value::Call(name.clone(), args));
        if id != UNKNOWN {
            self.calls.entry(name).or_default().push(id);
        }
        id
    }
}
type Bindings = BTreeMap<String, Id>;
struct Block {
    indent: usize,
    body: Body,
    vars: Bindings,
    globals: HashSet<String>,
    // Intern unresolved names in the lexical scope, never across functions
    // or files. Reassignment instead introduces a fresh definition ID.
    refs: std::cell::RefCell<HashMap<String, Id>>,
    // Conditions remaining after a direct early return in a function.
    residual: Vec<paths::Fact>,
}
enum Body {
    File,
    Label,
    Screen(String),
    Class(String),
    Def(String),
    /// Outgoing environments for the conditional's previous arms.
    Join {
        arms: Vec<Bindings>,
        exhaustive: bool,
        tests: Vec<paths::Fact>,
        returns: usize,
    },
}
impl Block {
    fn new(indent: usize, body: Body) -> Self {
        Self {
            indent,
            body,
            vars: Bindings::new(),
            globals: HashSet::new(),
            refs: Default::default(),
            residual: vec![],
        }
    }
}
pub(super) struct Unit {
    file: Arc<str>,
    blocks: Vec<Block>,
    skip_below: Option<usize>,
}
fn identifier(s: &str) -> bool {
    s.len() <= 128
        && s.starts_with(|c: char| c == '_' || c.is_alphabetic())
        && s.chars().all(|c| c == '_' || c.is_alphanumeric())
}
fn string(t: Token<'_>) -> Option<String> {
    let s = t.literal()?;
    if s.len() > MAX_TEXT {
        return None;
    }
    if t.raw() {
        Some(s.into())
    } else {
        lexer::decode(s, false)
    }
}
fn code<'a>(t: &[Token<'a>], i: usize) -> &'a str {
    t.get(i).map_or("", |x| x.code)
}
/// Index after a matching bracket. A mismatched/unfinished expression is
/// opaque even when the Ren'Py lexer can continue with later statements.
fn close(t: &[Token<'_>], start: usize) -> Option<usize> {
    let mut stack = [""; MAX_DEPTH];
    let mut depth = 0usize;
    for (i, a) in t.iter().enumerate().skip(start) {
        match a.code {
            "(" | "[" | "{" => {
                *stack.get_mut(depth)? = match a.code {
                    "(" => ")",
                    "[" => "]",
                    _ => "}",
                };
                depth += 1;
            }
            ")" | "]" | "}" => {
                depth = depth.checked_sub(1)?;
                if a.code != stack[depth] {
                    return None;
                }
                if depth == 0 {
                    return Some(i + 1);
                }
            }
            _ => (),
        }
    }
    None
}
fn split<'a, 'b>(t: &'b [Token<'a>], sep: &str) -> Vec<&'b [Token<'a>]> {
    let mut parts = Vec::new();
    let (mut i, mut first) = (0, 0);
    while i < t.len() {
        if matches!(t[i].code, "(" | "[" | "{") {
            i = close(t, i).unwrap_or(t.len());
            continue;
        }
        if t[i].code == sep {
            parts.push(&t[first..i]);
            first = i + 1;
        }
        i += 1;
    }
    if first < t.len() {
        parts.push(&t[first..]);
    }
    parts
}
