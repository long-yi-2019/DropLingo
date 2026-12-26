use super::*;
use droplingo_model::{performance::Workload, usage::Stage};
mod history;

#[derive(Clone, Copy, Deserialize, Debug)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Calibration {
    pub batches: usize,
    pub tokens: u64,
    pub requests: u64,
}
impl Calibration {
    pub(super) fn validate(&self) -> Result<(), String> {
        if !(1..=32).contains(&self.batches)
            || !(10_000..=2_000_000).contains(&self.tokens)
            || !(1..=128).contains(&self.requests)
        {
            return Err("试译须设 1～32 批、1 万～200 万 Token、1～128 次请求。".into());
        }
        Ok(())
    }
}

#[derive(Default, Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Forecast {
    pub input: u64,
    pub output: u64,
    pub tokens: u64,
    pub requests: u64,
    pub seconds: u64,
    pub cached: Option<u64>,
    pub samples: u64,
    pub current: u64,
    pub token_error: f64,
    pub time_error: f64,
    pub remaining: usize,
    pub problem: String,
}
use droplingo_model::forecast::{Features, Predictor};
use history::Tracker;
use std::time::Instant;

impl Workspace {
    fn performance_key(&self, s: &Selection, mode: &str, direct: bool) -> String {
        self.signature(&format!("performance-v1/{}/{mode}/{direct}", s.language))
    }

    pub(super) fn metered_run(
        &self,
        s: &Selection,
        model: &dyn Brain,
        options: &Options,
        limits: Option<Calibration>,
    ) -> Result<(Option<OpenAiTranslator>, Tracker), String> {
        let Some(client) = model.http() else {
            return Ok((None, Tracker::default()));
        };
        if self.policy.is_none() && limits.is_none() && self.attempt_limit.is_none() {
            return Ok((None, Tracker::default()));
        }
        let mut meter = self
            .open(s, "fast")?
            .meter(self.policy.clone().unwrap_or_default())?;
        if let Some(cap) = self.attempt_limit {
            meter = meter.with_attempt_limit(cap)?;
        }
        if let Some(cap) = limits {
            cap.validate()?;
            meter = meter.with_calibration(cap.tokens, cap.requests)?;
        }
        // The cap lives on the game ledger, not on a single run. Allow a
        // small game enough headroom for a single conservative reservation.
        let budget = s
            .compatibility
            .estimates
            .get(options.mode.as_str())
            .map(|cost| cost.tokens.div_ceil(10))
            .unwrap_or(0)
            .max(12_000);
        meter = meter.with_repair_limit(budget)?;
        let scope = self.performance_key(s, &options.mode, client.is_direct());
        let tracker = Tracker::load(&self.root, &scope);
        let record = tracker.recorder(&self.root, scope, options.mode == "fast");
        Ok((
            Some(
                client
                    .clone()
                    .with_meter(meter)
                    .with_circuit(options.breaker_threshold)
                    .observe(record),
            ),
            tracker,
        ))
    }
    pub(super) fn forecasting(
        &self,
        s: &Selection,
        plan: &Plan,
        opt: &Options,
        store: &Store,
        tracker: Tracker,
    ) -> Result<Live, String> {
        Live::new(s, plan, opt, Some(store), tracker, 0)
    }
}
impl Jobs {
    /// Take a lightweight immutable snapshot. Do not hold the selection lock
    /// while modeling a long script, or open a network client to quote it.
    pub fn forecast(
        &self,
        w: &Workspace,
        o: Options,
        resume: bool,
        include_analysis: bool,
    ) -> Result<Forecast, String> {
        config(&o, false)?;
        let s = self
            .exclusive()?
            .as_ref()
            .filter(|s| s.count > 0)
            .ok_or(NO_GAME)?
            .clone();
        let plan = Plan::new(&s.entries, &s.scenes, &o)?;
        let store = if resume || (include_analysis && w.root.join("workspaces").is_dir()) {
            Some(w.open(&s, &o.mode)?)
        } else {
            None
        };
        let mut analyze = include_analysis && o.mode == "quality" && !resume;
        if let Some(db) = &store {
            if resume {
                let state = w.state(&s, db)?;
                if !state.compatible || encode_options(&state.options)? != encode_options(&o)? {
                    return Err(INCOMPATIBLE.into());
                }
            } else if analyze {
                let scope = w.signature(&format!("analysis/{PROMPT_VERSION}/{}", s.fingerprint));
                analyze = db.recommendations(&scope)?.is_none();
            }
        }
        let tracker = Tracker::load(&w.root, &w.performance_key(&s, &o.mode, w.direct));
        let live = Live::new(
            &s,
            &plan,
            &o,
            store.as_ref().filter(|_| resume),
            tracker,
            if analyze { s.analysis_calls } else { 0 },
        )?;
        let queued = if resume {
            store.as_ref().ok_or(NO_TASK)?.recovery()?.queued
        } else {
            0
        };
        Ok(live.quote(live.pending, queued))
    }
}

#[derive(Default, Clone, Copy)]
struct Group {
    count: u64,
    rows: u64,
    chars: u64,
    input: f64,
    output: f64,
    ms: f64,
}
impl Group {
    fn change(&mut self, f: Features, adding: bool) {
        let sign = if adding { 1. } else { -1. };
        if adding {
            self.count += 1;
            self.rows += f.rows;
            self.chars += f.chars
        } else {
            self.count -= 1;
            self.rows -= f.rows;
            self.chars -= f.chars
        }
        self.input += sign * f.input;
        self.output += sign * f.output;
        self.ms += sign * f.ms;
    }
    fn mean(self) -> Features {
        let n = self.count as f64;
        Features {
            rows: (self.rows as f64 / n).round() as u64,
            chars: (self.chars as f64 / n).round() as u64,
            input: self.input / n,
            output: self.output / n,
            ms: self.ms / n,
        }
    }
}
#[derive(Default)]
struct Outstanding {
    translate: Option<Workload>,
    review: Option<Workload>,
}
#[derive(Default)]
struct PlanCost {
    // Group similarly sized requests for stable estimates without a second
    // pass over hundreds of thousands of lines on each progress event.
    groups: BTreeMap<(Stage, u8), Group>,
    owners: Vec<usize>,
    batches: Vec<Outstanding>,
    polish: std::collections::VecDeque<(usize, Workload)>,
    fast: bool,
}
impl PlanCost {
    fn change(&mut self, stage: Stage, work: Workload, adding: bool) {
        let bin = match work.rows {
            0..=1 => 0,
            2..=6 => 1,
            7..=15 => 2,
            _ => 3,
        };
        self.groups
            .entry((stage, bin))
            .or_default()
            .change(work.baseline(stage, self.fast), adding);
    }
    fn register(&mut self, stage: Stage, w: Workload) -> Option<Workload> {
        if w.rows == 0 {
            return None;
        }
        self.change(stage, w, true);
        Some(w)
    }
    fn complete(&mut self, p: &TaskProgress) {
        if let Some(id) = p.batch_id {
            let idx = self.owners[id];
            if let Some(w) = self.batches[idx].translate.take() {
                self.change(Stage::Translate, w, false)
            }
            if p.stage == "translating" {
                if let Some(w) = self.batches[idx].review.take() {
                    self.change(Stage::Review, w, false)
                }
            }
        }
        if p.stage == "polish" {
            while self
                .polish
                .front()
                .is_some_and(|(end, _)| *end <= p.pipeline_done)
            {
                let (_, w) = self.polish.pop_front().unwrap();
                self.change(Stage::Polish, w, false);
            }
        }
    }
}

pub(in crate::jobs::tasks) struct Live {
    tracker: Tracker,
    cost: PlanCost,
    pending: usize,
    typical_row: Workload,
    parallel: usize,
    start: Instant,
}
impl Live {
    fn new(
        s: &Selection,
        plan: &Plan,
        opt: &Options,
        store: Option<&Store>,
        tracker: Tracker,
        analysis: usize,
    ) -> Result<Self, String> {
        let mut done = HashSet::new();
        let mut drafted = HashSet::new();
        let mut skip_polish = HashSet::new();
        let mut cursor = 0;
        if let Some(db) = store {
            done = db.translated_ids()?;
            drafted = db.drafts()?.into_keys().collect();
            if opt.polish {
                skip_polish = db.locked()?;
                skip_polish.extend(db.inherited_ids()?);
                skip_polish.extend(db.refused_ids()?);
                if let Some(state) = db.status()? {
                    cursor = match state.stage.as_str() {
                        "polish" => state.stage_done,
                        "complete" => s.count,
                        _ => 0,
                    };
                }
            }
        }
        let fixed: HashSet<_> = opt.terms.iter().map(|t| t.source.as_str()).collect();
        let mut cost = PlanCost {
            fast: opt.mode == "fast",
            owners: vec![0; s.count],
            ..Default::default()
        };
        for _ in 0..analysis {
            cost.change(Stage::Analyze, Workload::default(), true)
        }
        let rules = opt
            .rules
            .iter()
            .any(|r| r.enabled && r.stage == "pre")
            .then(|| RuleSet::new(&opt.rules, &opt.terms))
            .transpose()?;
        let mut typical_row = Workload::default();
        for batch in &plan.batches {
            let (mut a, mut b, mut c) = (
                Workload::default(),
                Workload::default(),
                Workload::default(),
            );
            for &id in &batch.ids {
                cost.owners[id] = cost.batches.len();
                let row = &s.entries[plan.unique[id]];
                typical_row.push(&row.source);
                if fixed.contains(row.source.as_str()) {
                    continue;
                }
                if opt.polish
                    && id >= cursor
                    && row.kind != Kind::Character
                    && !skip_polish.contains(&id)
                {
                    c.push(&row.source)
                }
                if done.contains(&id) {
                    continue;
                }
                if !drafted.contains(&id) {
                    if let Some(rules) = &rules {
                        a.push(&rules.pre(row)?)
                    } else {
                        a.push(&row.source)
                    }
                }
                if opt.review
                    && (plan.ambiguous(id)
                        || matches!(row.kind, Kind::Choice | Kind::Character)
                        || row.source.contains(['[', '{'])
                        || row.source.chars().count() > 140)
                {
                    b.push(&row.source)
                }
            }
            let translate = cost.register(Stage::Translate, a);
            let review = cost.register(Stage::Review, b);
            if let Some(w) = cost.register(Stage::Polish, c) {
                cost.polish.push_back((batch.ids.last().unwrap() + 1, w))
            }
            cost.batches.push(Outstanding { translate, review });
        }
        let n = typical_row.rows.max(1);
        let typical_row = Workload {
            rows: 1,
            source: typical_row.source.div_ceil(n),
            chars: typical_row.chars.div_ceil(n),
            answer: typical_row.answer.div_ceil(n),
        };
        Ok(Self {
            typical_row,
            cost,
            tracker,
            pending: s.count.saturating_sub(done.len()),
            parallel: opt.concurrency,
            start: Instant::now(),
        })
    }
    pub(super) fn remaining(&mut self, p: &TaskProgress) -> Option<Forecast> {
        self.cost.complete(p);
        Some(self.quote(p.total.saturating_sub(p.done), p.recovery.queued))
    }
    pub(super) fn after_sample(&self, task: &Task) -> Option<Forecast> {
        Some(self.quote_with_width(
            task.total.saturating_sub(task.done),
            task.recovery.queued,
            false,
        ))
    }
    fn quote(&self, remaining: usize, queued: usize) -> Forecast {
        self.quote_with_width(remaining, queued, true)
    }
    fn quote_with_width(&self, pending: usize, queued: usize, use_observed: bool) -> Forecast {
        let remaining = pending.saturating_add(queued);
        let (history, current, elapsed, throttled) = self.tracker.snapshot();
        let empty = Predictor::default();
        let mut known = false;
        let mut hits = 0.;
        let mut token_error = 0.;
        let mut time_error = 0.;
        let mut tokens = 0.;
        let mut seconds = 0.;
        let mut input = 0.;
        let mut requests = 0.;

        let samples = history
            .curves
            .values()
            .fold(0u64, |n, fit| n.saturating_add(fit.samples()));
        let mut width = 1. + (self.parallel as f64 - 1.) * 0.5;
        // Never infer provider latency from time spent in the UI. Elapsed here
        // only spans execution since the latest start/resume.
        if use_observed && current >= 4 && elapsed >= 1000 {
            let observed = (elapsed as f64 / self.start.elapsed().as_millis().max(1) as f64)
                .clamp(1., self.parallel as f64);
            let weight = (current as f64 / 20.).min(0.85);
            width += weight * (observed - width);
        }
        if throttled {
            width = 1.
        }
        let factor = 1. + (history.retries as f64 / history.attempts.max(10) as f64).min(0.25);
        // Queue length is known. Estimate its serial, single-row calls using
        // the average row shape from this game's plan, even after a restart.
        let regular = self
            .cost
            .groups
            .iter()
            .filter(|(_, group)| group.count > 0)
            .map(|(&(stage, _), group)| (stage, group.mean(), group.count as f64 * factor, false));
        let repairs = (queued > 0).then(|| {
            (
                Stage::Translate,
                self.typical_row.baseline(Stage::Translate, self.cost.fast),
                queued as f64,
                true,
            )
        });
        for (stage, shape, calls, serial) in regular.chain(repairs) {
            let estimate = history.curves.get(&stage).unwrap_or(&empty).predict(shape);
            requests += calls;
            if let Some(read) = estimate.cached {
                known = true;
                hits += read * calls
            }
            input += estimate.input * calls;
            let batch_tokens = (estimate.input + estimate.output) * calls;
            tokens += batch_tokens;
            token_error += batch_tokens * estimate.token_error;
            let parallel = if serial || matches!(stage, Stage::Analyze | Stage::Polish) {
                1.
            } else {
                width.min((calls / factor).max(1.))
            };
            let duration = estimate.ms * calls / (1000. * parallel);
            seconds += duration;
            time_error += duration * estimate.time_error;
        }
        let input = input.round() as u64;
        let tokens = tokens.round() as u64;
        Forecast {
            input,
            output: tokens.saturating_sub(input),
            tokens,
            requests: requests.ceil() as u64,
            seconds: seconds.ceil() as u64,
            cached: known.then(|| (hits.round() as u64).min(input)),
            samples,
            current,
            remaining,
            time_error: (time_error / seconds.max(0.001)).min(1.),
            token_error: (token_error / tokens.max(1) as f64).min(1.),
            problem: String::new(),
        }
    }
}
