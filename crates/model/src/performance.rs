//! Numeric features only. Never retain prompts, credentials or an individual string.
use crate::{
    forecast::{Actual, Features},
    usage::Stage,
};

#[derive(Clone, Copy, Default, Debug)]
pub struct Workload {
    pub rows: u64,
    pub chars: u64,
    pub source: u64,
    pub answer: u64,
}
impl Workload {
    pub fn push(&mut self, text: &str) {
        let mut ascii = 0u64;
        let mut other = 0u64;
        for c in text.chars() {
            if c.is_ascii() {
                ascii += 1
            } else {
                other += 1
            }
        }
        self.rows += 1;
        self.chars += ascii + other;
        self.source += ascii.div_ceil(4) + other;
        self.answer += 9 + ascii.div_ceil(5) + other.div_ceil(2);
    }
    /// Same cold-start priors as the scan report. Fit the residuals against
    /// exactly the same features on the wire and during planning.
    pub fn baseline(self, stage: Stage, fast: bool) -> Features {
        let input = match stage {
            Stage::Analyze => 1670,
            Stage::Translate => (if fast { 620 } else { 920 }) + self.rows * 32 + self.source,
            Stage::Review | Stage::Polish => 1000 + self.rows * 57 + self.source + self.answer,
        };
        let (output, ms) = if stage == Stage::Analyze {
            (365, 2150)
        } else {
            (self.answer, 400 + 6 * self.answer)
        };
        Features {
            input: input as f64,
            output: output as f64,
            ms: ms as f64,
            rows: self.rows,
            chars: self.chars,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Attempt {
    pub stage: Stage,
    pub work: Workload,
    pub actual: Option<Actual>,
    pub retry: bool,
    pub throttled: bool,
    pub success: bool,
    pub elapsed_ms: u64,
}
