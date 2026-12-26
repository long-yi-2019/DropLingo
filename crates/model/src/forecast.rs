//! Numeric request model. Caller isolates stages, language, service and generation mode.
use serde::{Deserialize, Serialize};

#[cfg(test)]
mod tests;

/// One request (or an average request), before dispatch. Units throughout are
/// tokens and milliseconds. No price, original text or credentials are stored.
#[derive(Clone, Copy, Debug, Default)]
pub struct Features {
    pub rows: u64,
    pub chars: u64,
    pub input: f64,
    pub output: f64,
    pub ms: f64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Actual {
    pub input: u64,
    pub output: u64,
    pub cached: Option<u64>,
    pub ms: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct Prediction {
    pub input: f64,
    pub output: f64,
    /// Expected cache hits in tokens. None means no cache statistics yet.
    pub cached: Option<f64>,
    pub ms: f64,
    pub samples: u64,
    pub time_error: f64,
    pub token_error: f64,
}

// Recent calls should eventually outweigh stale conditions after a change of
// server load. Lambda=0.97 leaves about 5% weight on a call 100 samples back.
const RETAIN: f64 = 0.97;

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Predictor {
    samples: u64,
    input: Fit,
    output: Fit,
    latency: Fit,
    hits: f64,
    reported: f64,
    time_error: f64,
    token_error: f64,
}

// Square-root recursive least squares. Keep the upper triangle of the
// augmented QR system [X | residual], independent of the number of samples.
// Givens rotations avoid forming X'X or inverting a near-singular matrix.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Fit([[f64; 5]; 4]);

const RIDGE_ROOT: f64 = 0.22;

impl Default for Fit {
    fn default() -> Self {
        let mut r = [[0.; 5]; 4];
        for (i, line) in r.iter_mut().enumerate() {
            line[i] = RIDGE_ROOT;
        }
        Self(r)
    }
}

impl Fit {
    fn valid(&self) -> bool {
        self.0.iter().enumerate().all(|(i, r)| {
            r[i] >= RIDGE_ROOT * 0.99
                && r[..i].iter().all(|v| *v == 0.)
                && r.iter().all(|v| v.abs() < 1e12)
        })
    }

    fn append(&mut self, mut row: [f64; 5]) {
        for (i, base) in self.0.iter_mut().enumerate() {
            if row[i] == 0. {
                continue;
            }
            let norm = base[i].hypot(row[i]);
            let (c, s) = (base[i] / norm, row[i] / norm);
            base[i] = norm;
            for j in i + 1..5 {
                (base[j], row[j]) = (c * base[j] + s * row[j], c * row[j] - s * base[j]);
            }
        }
    }

    fn update(&mut self, x: [f64; 4], residual: f64) {
        for value in self.0.iter_mut().flatten() {
            *value *= RETAIN.sqrt();
        }
        // Replenish the fixed ridge after discounting. This also keeps
        // identical batches and unreported cache hits well-conditioned.
        for j in 0..4 {
            let mut row = [0.; 5];
            row[j] = RIDGE_ROOT * (1. - RETAIN).sqrt();
            self.append(row);
        }
        self.append([x[0], x[1], x[2], x[3], residual]);
    }

    fn predict(&self, x: [f64; 4]) -> f64 {
        let mut beta = [0.; 4];
        for i in (0..4).rev() {
            let row = &self.0[i];
            beta[i] = (row[4] - dot(&row[i + 1..4], &beta[i + 1..])) / row[i];
        }
        dot(&x, &beta)
    }
}

fn dot(xs: &[f64], ys: &[f64]) -> f64 {
    xs.iter().zip(ys).map(|(x, y)| x * y).sum()
}

impl Features {
    fn valid(self) -> bool {
        self.rows < 1_000_000
            && self.chars < 100_000_000
            && [self.input, self.output, self.ms]
                .iter()
                .all(|v| (0.0..1e9).contains(v) && *v > 0.)
    }

    fn shape(self, base: f64) -> [f64; 4] {
        [
            1.,
            self.rows as f64 / 16.,
            self.chars as f64 / 1024.,
            base / 1000.,
        ]
    }
}

fn timing(input: f64, hit: f64, output: f64) -> [f64; 4] {
    [1., (input - hit) / 1024., hit / 1024., output / 256.]
}

fn nominal(output: f64) -> f64 {
    400. + 6. * output
}

fn error(estimate: f64, actual: f64) -> f64 {
    (estimate - actual).abs() / estimate.max(actual).max(1.)
}

impl Predictor {
    pub fn samples(&self) -> u64 {
        self.samples
    }

    /// Validate a deserialized record before restoring it.
    pub fn valid(&self) -> bool {
        self.input.valid()
            && self.output.valid()
            && self.latency.valid()
            && (0.0..1e11).contains(&self.reported)
            && (0.0..=self.reported).contains(&self.hits)
            && (0.0..=1.).contains(&self.time_error)
            && (0.0..=1.).contains(&self.token_error)
    }

    fn cache_rate(&self) -> Option<f64> {
        (self.reported > 0.).then(|| self.hits / self.reported)
    }

    pub fn predict(&self, f: Features) -> Prediction {
        if self.samples == 0 || !f.valid() {
            let clean = |v: f64| if v.is_finite() { v.max(0.) } else { 0. };
            return Prediction {
                input: clean(f.input),
                output: clean(f.output),
                cached: None,
                ms: clean(f.ms),
                samples: 0,
                time_error: 0.5,
                token_error: 0.35,
            };
        }
        // Shrink toward the known cold prior while there are too few
        // observations to identify the slopes. Limit unsafe extrapolation.
        let weight = (self.samples as f64 / 8.).min(1.);
        let adapt = |base: f64, offset: f64| base + weight * offset.clamp(-0.9 * base, 5. * base);
        let input = adapt(f.input, self.input.predict(f.shape(f.input)));
        let output = adapt(f.output, self.output.predict(f.shape(f.output)));
        let cached = self.cache_rate().map(|r| r * input);
        let est = nominal(output)
            + self
                .latency
                .predict(timing(input, cached.unwrap_or_default(), output));
        Prediction {
            input,
            output,
            cached,
            ms: adapt(f.ms, est - f.ms),
            samples: self.samples,
            time_error: self.time_error.max(0.08),
            token_error: self.token_error.max(0.06),
        }
    }

    /// Observe a settled successful call. Rejections and unmetered calls
    /// belong in the billing ledger only. Errors use the pre-update forecast.
    pub fn observe(&mut self, f: Features, a: Actual) {
        if !f.valid()
            || a.input == 0
            || a.ms == 0
            || a.output == 0
            || a.input > 100_000_000
            || a.output > 100_000_000
        {
            return;
        }
        let p = self.predict(f);
        let (input, output, ms) = (a.input as f64, a.output as f64, a.ms as f64);
        let known = a.cached.filter(|hit| *hit <= a.input);
        let hit = known.map_or_else(
            || self.cache_rate().unwrap_or_default() * input,
            |h| h as f64,
        );
        let token_error = error(p.input, input).max(error(p.output, output));
        self.time_error = 0.92 * p.time_error + 0.08 * error(p.ms, ms);
        self.token_error = 0.92 * p.token_error + 0.08 * token_error;

        // Bound one observation's innovation without discarding a sustained
        // shift. Fit token corrections on source features, time on actual
        // measured tokens, so token prediction errors don't bias latency.
        let update = |fit: &mut Fit, x, base: f64, value: f64| {
            let fitted = base + fit.predict(x);
            let limit = fitted.max(0.5 * base);
            fit.update(x, fitted - base + (value - fitted).clamp(-limit, limit));
        };
        update(&mut self.input, f.shape(f.input), f.input, input);
        update(&mut self.output, f.shape(f.output), f.output, output);
        update(
            &mut self.latency,
            timing(input, hit, output),
            nominal(output),
            ms,
        );
        if known.is_some() {
            self.hits = self.hits * RETAIN + hit;
            self.reported = self.reported * RETAIN + input;
        }
        self.samples = self.samples.saturating_add(1);
    }
}
