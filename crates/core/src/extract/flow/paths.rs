//! Bounded symbolic guards. A join with tests [a, b] has three ordered
//! alternatives: a, !a & b, !a & !b. Tests are shared by all definitions
//! merged at that program point. Unknown expressions get a fresh symbol.
use super::*;

pub(super) const MAX_ALTERNATIVES: usize = 64;
pub(super) const MAX_FACTS: usize = 32;

#[derive(Default)]
pub(super) struct Index {
    pub joins: HashMap<Id, Arc<[Fact]>>,
    pub nodes: HashMap<Id, Vec<Fact>>,
    pub sites: HashMap<usize, Vec<Fact>>,
    pub constants: HashMap<Id, bool>,
}

#[derive(Clone, Eq, PartialEq)]
pub(super) struct Fact {
    pub symbol: Id,
    pub test: Test,
    pub positive: bool,
}

#[derive(Clone, Eq, PartialEq)]
pub(super) enum Test {
    Truth,
    PositiveNumber,
    Equals(Arc<str>),
    Invocation(Id),
}

impl Fact {
    pub fn call(function: Id, call: Id) -> Self {
        Self {
            symbol: function,
            test: Test::Invocation(call),
            positive: true,
        }
    }

    pub fn negate(mut self) -> Self {
        self.positive = !self.positive;
        self
    }

    fn conflicts(&self, other: &Fact) -> bool {
        if self.symbol != other.symbol {
            return false;
        }
        if self.test == other.test {
            return self.positive != other.positive;
        }
        // A known string equality also fixes the truthiness of that value.
        match (&self.test, &other.test) {
            (Test::Truth, Test::Equals(value)) if other.positive => {
                return value.is_empty() == self.positive
            }
            (Test::Equals(value), Test::Truth) if self.positive => {
                return value.is_empty() == other.positive
            }
            _ => (),
        }
        self.positive
            && other.positive
            && matches!(
                (&self.test, &other.test),
                (Test::Equals(_), Test::Equals(_)) | (Test::Invocation(_), Test::Invocation(_))
            )
    }
}

pub(super) fn arm(tests: &[Fact], i: usize) -> impl Iterator<Item = Fact> + '_ {
    tests
        .iter()
        .take(i)
        .cloned()
        .map(Fact::negate)
        .chain(tests.get(i).cloned())
}

#[derive(Clone, Default)]
pub(super) struct Conditions(Vec<Fact>);

impl Conditions {
    pub fn predicates(&self) -> impl Iterator<Item = &Fact> {
        self.0
            .iter()
            .filter(|f| !matches!(f.test, Test::Invocation(_)))
    }
    pub fn disjoint(&self, other: &Self) -> bool {
        self.0
            .iter()
            .any(|a| other.0.iter().any(|b| a.conflicts(b)))
    }
    // Distinguish an infeasible alternative from an exhausted work budget.
    pub fn add(&mut self, f: Fact) -> Result<bool, ()> {
        if self.0.iter().any(|g| f.conflicts(g)) {
            return Ok(false);
        }
        if !self.0.contains(&f) {
            if self.0.len() >= MAX_FACTS {
                return Err(());
            }
            self.0.push(f);
        }
        Ok(true)
    }
    pub fn merge(&mut self, other: &Self) -> Result<bool, ()> {
        for f in &other.0 {
            if !self.add(f.clone())? {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

impl Program {
    pub(super) fn guarded_node(&mut self, id: Id, guards: Vec<Fact>) {
        self.used += 32 + std::mem::size_of_val(guards.as_slice());
        self.paths.nodes.insert(id, guards);
    }
    pub(super) fn boolean(&mut self, truth: bool) -> Id {
        let id = self.node(Value::Unknown);
        if id != UNKNOWN {
            self.used += 32;
            self.paths.constants.insert(id, truth);
        }
        id
    }
    pub(super) fn choice(&mut self, ids: Vec<Id>, tests: Arc<[Fact]>) -> Id {
        if tests.is_empty() || ids.len() != tests.len() + 1 {
            return self.join(ids);
        }
        let id = self.node(Value::Phi(ids));
        if id != UNKNOWN {
            self.used += 32 + std::mem::size_of_val(tests.as_ref());
            self.paths.joins.insert(id, tests);
        }
        id
    }
}

impl Unit {
    pub(super) fn predicate(&self, p: &mut Program, mut t: &[Token<'_>]) -> Fact {
        let mut positive = true;
        loop {
            if code(t, 0) == "not" {
                positive = !positive;
                t = &t[1..];
            } else if code(t, 0) == "(" && close(t, 0) == Some(t.len()) {
                t = &t[1..t.len() - 1];
            } else {
                break;
            }
        }
        let name = code(t, 0);
        let test = if t.len() == 1 && identifier(name) {
            Some(Test::Truth)
        } else if t.len() == 3 && identifier(name) && code(t, 1) == ">" && code(t, 2) == "0" {
            Some(Test::PositiveNumber)
        } else if t.len() == 4
            && identifier(name)
            && matches!(code(t, 1), "=" | "!")
            && code(t, 2) == "="
        {
            if t[1].code == "!" {
                positive = !positive;
            }
            match t[3].code {
                "True" => Some(Test::Truth),
                "False" => {
                    positive = !positive;
                    Some(Test::Truth)
                }
                _ => string(t[3])
                    .filter(|s| s.len() <= 128)
                    .map(|s| Test::Equals(s.into())),
            }
        } else {
            None
        };
        let symbol = match test {
            None => p.node(Value::Unknown),
            _ if matches!(name, "True" | "False") => p.boolean(name == "True"),
            _ => self.lookup(p, name),
        };
        Fact {
            symbol,
            positive,
            test: test.unwrap_or(Test::Truth),
        }
    }

    pub(super) fn conditions(&self) -> Vec<Fact> {
        let mut facts = vec![];
        for b in self.blocks.iter().rev() {
            let Body::Join { arms, tests, .. } = &b.body else {
                facts.extend(b.residual.iter().take(MAX_FACTS + 1 - facts.len()).cloned());
                break;
            };
            facts.extend(arm(tests, arms.len()).take(MAX_FACTS + 1 - facts.len()));
        }
        facts
    }
}
