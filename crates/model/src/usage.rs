//! One meter for every HTTP attempt in a desktop budget. The persistence
//! hook receives only numeric totals and runs under the same lock as the cap.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const CALIBRATION_LIMIT: &str = "试译额度不足以覆盖下一次请求，已停止试译。";
pub const REPAIR_LIMIT: &str = "自动修复额度不足以覆盖下一次请求，已保留原文。";
const LIMIT: &str = "剩余预算不足以覆盖下一次模型请求，请提高上限或停止任务。";
const STORAGE: &str = "无法保存模型用量，已停止请求。";
const OVERRUN: &str = "模型用量超过预留，已停止后续请求。请核对账单后清零累计。";
pub(super) const MAX_OUTPUT: u64 = 4096;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Policy {
    /// Zero disables this cap.
    pub token_limit: u64,
    pub cost_limit: f64,
    /// Yuan per million tokens. Missing cache price means no assumed discount.
    pub input_price: f64,
    pub cached_price: Option<f64>,
    pub output_price: f64,
}

impl Policy {
    pub fn validate(&self) -> Result<(), String> {
        let rates = [
            self.input_price,
            self.output_price,
            self.cached_price.unwrap_or_default(),
            self.cost_limit,
        ];
        if rates.iter().any(|v| !v.is_finite() || *v < 0.) {
            return Err("金额上限和单价须为非负的有效数字。".into());
        }
        if self.cost_limit > 0. && !self.price_ready() {
            return Err("设置金额上限前，请填写每百万输入和输出 Token 的单价。".into());
        }
        if self.cached_price.is_some_and(|v| v > self.input_price) {
            return Err("缓存读取单价不能高于普通输入单价。".into());
        }
        Ok(())
    }

    pub fn price_ready(&self) -> bool {
        self.input_price > 0. && self.output_price > 0.
    }

    pub(super) fn limited(&self) -> bool {
        self.token_limit > 0 || self.cost_limit > 0.
    }

    fn charge(&self, input: u64, output: u64, hit: u64) -> (f64, f64) {
        if !self.price_ready() {
            return (0., 0.);
        }
        let read_price = self.cached_price.unwrap_or(self.input_price);
        let cost = ((input - hit) as f64 * self.input_price
            + hit as f64 * read_price
            + output as f64 * self.output_price)
            / 1e6;
        let saved = hit as f64 * (self.input_price - read_price) / 1e6;
        (cost, saved)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    Analyze,
    Translate,
    Review,
    Polish,
}

impl Stage {
    pub(super) fn from_task(task: &str) -> Option<Self> {
        match task {
            "analyze" => Some(Self::Analyze),
            "translate" => Some(Self::Translate),
            "review" => Some(Self::Review),
            "polish" => Some(Self::Polish),
            _ => None, // The lab's judge is not a translation pipeline stage.
        }
    }
}

/// A breakdown of already counted attempts. Only the global ledger holds
/// reservations and enforces limits, including amounts from older versions.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct StageUsage {
    pub requests: u64,
    pub input: u64,
    pub output: u64,
    pub cached: u64,
    pub reported_input: u64,
    pub retries: u64,
    pub throttled: u64,
    pub elapsed_ms: u64,
    pub cost: f64,
    pub saved: f64,
    pub unknown: u64,
    pub unpriced: u64,
    pub pending: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Usage {
    pub requests: u64,
    /// Already included in the main account. Keep the allowance for an
    /// unsettled repair even across crashes, just like the global exposure.
    pub repair_requests: u64,
    pub repair_tokens: u64,
    pub input: u64,
    pub output: u64,
    pub cached: u64,
    /// Denominator for the cache hit ratio. Excludes providers without cache details.
    pub reported_input: u64,
    pub retries: u64,
    pub throttled: u64,
    pub elapsed_ms: u64,
    pub cost: f64,
    pub saved: f64,
    /// Missing or malformed token data. Never fabricate a zero-token reply.
    pub unknown: u64,
    /// Requests made without both input and output prices.
    pub unpriced: u64,
    /// Unknown or pending requests without budget reservations.
    pub unreserved: u64,
    pub pending: u64,
    /// Conservative allowances held for pending or unknown requests only.
    pub reserved_tokens: u64,
    pub reserved_cost: f64,
    pub blocked: bool,
    /// Historical attempts with no stage information stay in totals only.
    pub stages: BTreeMap<Stage, StageUsage>,
}

/// Both aliases may describe the same input. Ignore absent, conflicting or
/// impossible cache figures without discarding otherwise valid totals.
pub fn cached_tokens(usage: &Value) -> Option<u64> {
    let input = usage["prompt_tokens"].as_u64()?;
    let mut cached = None;
    for value in [
        &usage["prompt_cache_hit_tokens"],
        &usage["prompt_tokens_details"]["cached_tokens"],
    ] {
        if !value.is_null() {
            let n = value.as_u64()?;
            if n > input || cached.is_some_and(|old| old != n) {
                return None;
            }
            cached = Some(n);
        }
    }
    let miss = &usage["prompt_cache_miss_tokens"];
    if !miss.is_null() && miss.as_u64()? != input - cached? {
        return None;
    }
    cached
}

pub(super) fn tokens(usage: &Value) -> Option<(u64, u64)> {
    let input = usage["prompt_tokens"].as_u64()?;
    let output = usage["completion_tokens"].as_u64()?;
    let total = input.checked_add(output)?;
    let sent = &usage["total_tokens"];
    if input == 0 || (!sent.is_null() && sent.as_u64()? != total) {
        return None;
    }
    Some((input, output))
}

/// Shared by the ledger and the scheduler, including unmetered lab runs.
#[derive(Clone, Copy)]
pub(super) struct Report {
    pub(super) input: u64,
    pub(super) output: u64,
    pub(super) cached: Option<u64>,
}

impl Report {
    pub(super) fn parse(usage: &Value) -> Option<Self> {
        let (input, output) = tokens(usage)?;
        Some(Self {
            input,
            output,
            cached: cached_tokens(usage),
        })
    }
}

#[derive(Clone, Default)]
pub(super) struct CacheSample(Arc<Mutex<(u64, u64)>>);

impl CacheSample {
    pub(super) fn record(&self, report: Option<Report>) {
        if let Some(Report {
            input,
            cached: Some(hit),
            ..
        }) = report
        {
            let mut sample = self.0.lock().unwrap_or_else(|e| e.into_inner());
            sample.0 = sample.0.saturating_add(input);
            sample.1 = sample.1.saturating_add(hit);
        }
    }

    pub(super) fn snapshot(&self) -> Option<(u64, u64)> {
        let sample = *self.0.lock().unwrap_or_else(|e| e.into_inner());
        (sample.0 != 0).then_some(sample)
    }
}

type Save = dyn Fn(&Usage) -> Result<(), String> + Send + Sync;

struct Account {
    policy: Policy,
    usage: Mutex<Usage>,
    save: Box<Save>,
    calibration: Option<(u64, u64)>,
    attempt_limit: Option<u64>,
    repair_limit: Option<u64>,
}

#[derive(Clone)]
pub struct Meter(Arc<Account>);

pub(super) struct Ticket {
    stage: Option<Stage>,
    repair: bool,
    input: u64,
    output: u64,
    cost: f64,
}

impl Meter {
    pub fn new(
        policy: Policy,
        mut initial: Usage,
        save: impl Fn(&Usage) -> Result<(), String> + Send + Sync + 'static,
    ) -> Result<Self, String> {
        policy.validate()?;
        if policy.limited() && initial.unreserved > 0 {
            return Err(
                "历史用量含无预留的未结算请求。请先核对账单并清零累计，再启用预算。".into(),
            );
        }
        if policy.cost_limit > 0. && initial.unpriced > 0 {
            return Err("历史用量含未计价的请求。请先核对账单并清零累计，再启用金额上限。".into());
        }
        // A durable preflight without a durable settlement may already have
        // been charged. Do not reclaim its reservation on process restart.
        initial.unknown = initial.unknown.saturating_add(initial.pending);
        initial.pending = 0;
        for stage in initial.stages.values_mut() {
            stage.unknown = stage.unknown.saturating_add(stage.pending);
            stage.pending = 0;
        }
        Ok(Self(Arc::new(Account {
            policy,
            usage: Mutex::new(initial),
            save: Box::new(save),
            calibration: None,
            attempt_limit: None,
            repair_limit: None,
        })))
    }

    /// The operation ceiling is relative to this run's starting ledger, while
    /// the game's own absolute token and currency limits still take priority.
    pub fn with_calibration(mut self, tokens: u64, requests: u64) -> Result<Self, String> {
        let account = Arc::get_mut(&mut self.0).ok_or(STORAGE)?;
        let start = account.usage.get_mut().map_err(|_| STORAGE)?;
        let ceiling = start
            .input
            .checked_add(start.output)
            .and_then(|n| n.checked_add(start.reserved_tokens))
            .and_then(|n| n.checked_add(tokens))
            .ok_or(CALIBRATION_LIMIT)?;
        account.calibration = Some((
            ceiling,
            start
                .requests
                .checked_add(requests)
                .ok_or(CALIBRATION_LIMIT)?,
        ));
        Ok(self)
    }
    pub fn with_attempt_limit(mut self, cap: u64) -> Result<Self, String> {
        Arc::get_mut(&mut self.0).ok_or(STORAGE)?.attempt_limit = Some(cap);
        Ok(self)
    }
    /// Absolute ceiling against the game ledger. Zero disables auto-repair.
    pub fn with_repair_limit(mut self, cap: u64) -> Result<Self, String> {
        Arc::get_mut(&mut self.0).ok_or(STORAGE)?.repair_limit = Some(cap);
        Ok(self)
    }
    pub fn snapshot(&self) -> Usage {
        self.0
            .usage
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .clone()
    }

    pub(super) fn limited(&self, repair: bool) -> bool {
        self.0.policy.limited()
            || self.0.calibration.is_some()
            || repair && self.0.repair_limit.is_some()
    }

    pub(super) fn reserve(
        &self,
        body: &Value,
        retry: bool,
        stage: Option<Stage>,
        repair: bool,
    ) -> Result<Ticket, String> {
        let policy = &self.0.policy;
        let mut guard = self.0.usage.lock().map_err(|_| STORAGE)?;
        if self
            .0
            .attempt_limit
            .is_some_and(|max| guard.requests >= max)
        {
            return Err(LIMIT.into());
        }
        if guard.blocked {
            return Err(OVERRUN.into());
        }
        let mut next = guard.clone();
        // Match the lab's worst-case byte allowance. Count each cached input
        // at its full price until the gateway reports an actual cache read.
        let (input, output) = if self.limited(repair) {
            (
                body.to_string().len() as u64 + 512,
                body["max_tokens"].as_u64().ok_or(LIMIT)?,
            )
        } else {
            (0, 0)
        };
        let (cost, _) = policy.charge(input, output, 0);
        next.reserved_tokens = next
            .reserved_tokens
            .checked_add(input)
            .and_then(|n| n.checked_add(output))
            .ok_or(LIMIT)?;
        next.reserved_cost += cost;
        let tokens = next
            .input
            .checked_add(next.output)
            .and_then(|n| n.checked_add(next.reserved_tokens))
            .ok_or(LIMIT)?;
        if (policy.token_limit > 0 && tokens > policy.token_limit)
            || (policy.cost_limit > 0. && next.cost + next.reserved_cost > policy.cost_limit)
            || !(next.cost + next.reserved_cost).is_finite()
        {
            return Err(LIMIT.into());
        }
        if self.0.calibration.is_some_and(|(max_tokens, max_calls)| {
            tokens > max_tokens || next.requests >= max_calls
        }) {
            return Err(CALIBRATION_LIMIT.into());
        }
        if repair {
            next.repair_tokens = next
                .repair_tokens
                .checked_add(input)
                .and_then(|v| v.checked_add(output))
                .ok_or(REPAIR_LIMIT)?;
            if self
                .0
                .repair_limit
                .is_some_and(|max| next.repair_tokens > max)
            {
                return Err(REPAIR_LIMIT.into());
            }
            next.repair_requests = next.repair_requests.checked_add(1).ok_or(REPAIR_LIMIT)?;
        }
        next.requests = next.requests.checked_add(1).ok_or(LIMIT)?;
        next.pending = next.pending.checked_add(1).ok_or(LIMIT)?;
        next.retries += u64::from(retry);
        next.unpriced += u64::from(!policy.price_ready());
        next.unreserved += u64::from(!self.limited(repair));
        if let Some(stage) = stage {
            let s = next.stages.entry(stage).or_default();
            s.requests += 1;
            s.pending += 1;
            s.retries += u64::from(retry);
            s.unpriced += u64::from(!policy.price_ready());
        }
        (self.0.save)(&next).map_err(|_| STORAGE)?;
        *guard = next;
        Ok(Ticket {
            stage,
            repair,
            input,
            output,
            cost,
        })
    }

    pub(super) fn settle(
        &self,
        ticket: Ticket,
        report: Option<Report>,
        elapsed: Duration,
        throttled: bool,
    ) -> Result<(), String> {
        let policy = &self.0.policy;
        let mut totals = self.0.usage.lock().map_err(|_| STORAGE)?;
        let u = &mut *totals;
        u.pending -= 1;
        u.elapsed_ms = u.elapsed_ms.saturating_add(elapsed.as_millis() as u64);
        u.throttled += u64::from(throttled);
        let mut stage = ticket.stage.and_then(|k| u.stages.get_mut(&k));
        if let Some(s) = stage.as_deref_mut() {
            s.pending -= 1;
            s.elapsed_ms = s.elapsed_ms.saturating_add(elapsed.as_millis() as u64);
            s.throttled += u64::from(throttled);
        }
        if let Some(Report {
            input,
            output,
            cached,
        }) = report
        {
            u.reserved_tokens -= ticket.input + ticket.output;
            u.reserved_cost = if u.reserved_tokens == 0 {
                0.
            } else {
                (u.reserved_cost - ticket.cost).max(0.)
            };
            u.unreserved -= u64::from(!self.limited(ticket.repair));
            if ticket.repair {
                u.repair_tokens = (u.repair_tokens - ticket.input - ticket.output)
                    .saturating_add(input)
                    .saturating_add(output);
            }
            u.input = u.input.saturating_add(input);
            u.output = u.output.saturating_add(output);
            let reported_input = if cached.is_some() { input } else { 0 };
            let hit = cached.unwrap_or(0);
            u.cached = u.cached.saturating_add(hit);
            u.reported_input = u.reported_input.saturating_add(reported_input);
            let (cost, saved) = policy.charge(input, output, hit);
            u.cost += cost;
            u.saved += saved;
            if let Some(s) = stage {
                s.input = s.input.saturating_add(input);
                s.output = s.output.saturating_add(output);
                s.cached = s.cached.saturating_add(hit);
                s.reported_input = s.reported_input.saturating_add(reported_input);
                s.cost += cost;
                s.saved += saved;
            }
            if self.limited(ticket.repair) && (input > ticket.input || output > ticket.output) {
                u.blocked = true;
            }
        } else {
            u.unknown += 1;
            if let Some(s) = stage {
                s.unknown += 1;
            }
        }
        if (self.0.save)(u).is_err() {
            // A second attempt cannot be sent while the durable account is stale.
            u.blocked = true;
            return Err(STORAGE.into());
        }
        if u.blocked {
            return Err(OVERRUN.into());
        }
        Ok(())
    }
}
