//! OpenAI-compatible translation for DropLingo.

mod analysis;
mod circuit;
mod context;
pub mod forecast;
pub mod performance;
pub mod prompts;
mod protect;
pub mod rules;
pub mod trial;
pub mod usage;
pub use analysis::{analysis_calls, candidates, Candidate, MAX_CANDIDATES};
pub use context::{Batch, MemoryNote, Options, Plan, Term};

use droplingo_core::{Entry, Translator};
use reqwest::blocking::{Client, Response};
use reqwest::header::{HeaderValue, RETRY_AFTER};
use reqwest::Url;
use serde_json::{json, Value};
use std::io::{ErrorKind, Read};
use std::net::Ipv4Addr;
use std::thread;
use std::time::{Duration, Instant};

const MAX_BODY: u64 = 1024 * 1024;
const TIMEOUT: &str = "模型请求超时，请稍后重试或增加超时时长";
const REFUSED: &str = "模型拒绝处理部分或全部文本。";

#[derive(Clone)]
pub struct OpenAiTranslator {
    circuit: Option<circuit::Circuit>,
    deferred: Option<circuit::Deferred>,
    repair: bool,
    direct: bool,
    trial: Option<trial::Trial>,
    meter: Option<usage::Meter>,
    observer: Option<std::sync::Arc<dyn Fn(performance::Attempt) + Send + Sync>>,
    cache: usage::CacheSample,
    variant: prompts::Variant,
    client: Client,
    endpoint: Url,
    model: String,
    api_key: String,
    timeout: Duration,
}

enum Failure {
    Transient(String, Duration),
    Fatal(String),
}

fn status_error(response: &Response, shared_gate: bool) -> Failure {
    let message = match response.status().as_u16() {
        408 => format!("HTTP 408，{TIMEOUT}"),
        429 => "模型服务限流（HTTP 429），请稍后重试".into(),
        n @ 500..=599 => format!("模型服务异常（HTTP {n}），请稍后重试"),
        n => return Failure::Fatal(format!("模型服务返回 HTTP {n}")),
    };
    let Some(header) = response.headers().get(RETRY_AFTER) else {
        return Failure::Transient(message, Duration::ZERO);
    };
    // Long or date-based delays are left to the caller. Never retry early.
    match header.to_str().ok().and_then(|s| s.parse::<u64>().ok()) {
        Some(seconds @ 0..=5) => Failure::Transient(message, Duration::from_secs(seconds)),
        Some(seconds @ 6..=120) if shared_gate => {
            Failure::Transient(message, Duration::from_secs(seconds))
        }
        _ => Failure::Fatal(message),
    }
}

impl OpenAiTranslator {
    pub fn new(
        base_url: &str,
        model: &str,
        api_key: &str,
        timeout: Duration,
    ) -> Result<Self, String> {
        let mut endpoint = Url::parse(base_url.trim()).map_err(|_| "模型服务地址无效")?;
        if !endpoint.username().is_empty()
            || endpoint.password().is_some()
            || endpoint.query().is_some()
            || endpoint.fragment().is_some()
        {
            return Err("模型服务地址不能包含用户信息、查询参数或片段".into());
        }
        let host = endpoint.host_str().ok_or("模型服务地址缺少主机名")?;
        let local = matches!(host, "localhost" | "[::1]")
            || host.parse::<Ipv4Addr>().is_ok_and(|ip| ip.is_loopback());
        if !(endpoint.scheme() == "https" || local && endpoint.scheme() == "http") {
            return Err("模型服务须使用 HTTPS，仅本机回环地址可用 HTTP".into());
        }
        let path = endpoint.path().trim_end_matches('/');
        let path = path.strip_suffix("/chat/completions").unwrap_or(path);
        endpoint.set_path(&format!("{path}/chat/completions"));

        if model.trim().is_empty() {
            return Err("请填写模型名称".into());
        }
        if timeout.is_zero() || Instant::now().checked_add(timeout).is_none() {
            return Err("模型超时时长无效".into());
        }
        let api_key = api_key.trim();
        if api_key.is_empty() && !local {
            return Err("远程模型服务需要 API 密钥".into());
        }
        HeaderValue::from_str(api_key).map_err(|_| "API 密钥格式无效")?;
        let mut builder = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never());
        if local {
            builder = builder.no_proxy();
        }
        let client = builder.build().map_err(|_| "无法创建模型服务客户端")?;
        // This route can use the entire completion allowance before returning
        // JSON. Keep provider-specific extensions off on untested endpoints.
        let direct = Self::default_direct(endpoint.as_str(), model);
        Ok(Self {
            circuit: None,
            deferred: None,
            repair: false,
            direct,
            trial: None,
            observer: None,
            meter: None,
            cache: usage::CacheSample::default(),
            variant: prompts::Variant::D,
            client,
            endpoint,
            model: model.trim().to_owned(),
            api_key: api_key.to_owned(),
            timeout,
        })
    }

    pub fn default_direct(endpoint: &str, model: &str) -> bool {
        model.trim() == "deepseek-v4.1-flash-1214"
            && Url::parse(endpoint).is_ok_and(|u| u.host_str() == Some("open.bohrium.com"))
    }
    pub fn is_direct(&self) -> bool {
        self.direct
    }

    pub fn observe(
        mut self,
        observer: impl Fn(performance::Attempt) + Send + Sync + 'static,
    ) -> Self {
        self.observer = Some(std::sync::Arc::new(observer));
        self
    }
    pub fn with_meter(mut self, meter: usage::Meter) -> Self {
        self.meter = Some(meter);
        self
    }

    pub fn meter(&self) -> Option<&usage::Meter> {
        self.meter.as_ref()
    }

    /// (Reported input, cache hits) from translation calls on this client and
    /// its clones. Does not include old ledger entries or other pipeline stages.
    pub fn cache_sample(&self) -> Option<(u64, u64)> {
        self.cache.snapshot()
    }

    // Every attempt is settled before cancellation or translation validation.
    fn request(
        &self,
        body: &Value,
        retry: bool,
        task: &str,
        data: Option<&Value>,
    ) -> Result<Value, Failure> {
        let stage = usage::Stage::from_task(task);
        let ticket = self
            .meter
            .as_ref()
            .map(|m| m.reserve(body, retry, stage, self.repair))
            .transpose()
            .map_err(Failure::Fatal)?;
        let start = Instant::now();
        let mut throttled = false;
        let mut status = None;
        let response = self.send(body, &mut status, &mut throttled);
        let elapsed = start.elapsed();
        let report = response
            .as_ref()
            .ok()
            .and_then(|r| usage::Report::parse(&r["usage"]));
        if stage == Some(usage::Stage::Translate) {
            self.cache.record(report);
        }
        if let (Some(meter), Some(ticket)) = (&self.meter, ticket) {
            meter
                .settle(ticket, report, elapsed, throttled)
                .map_err(Failure::Fatal)?;
        }
        if let (Some(observer), Some(stage), Some(data)) = (&self.observer, stage, data) {
            let mut work = performance::Workload::default();
            if let Some(items) = data["items"].as_array() {
                for row in items {
                    if let Some(text) = row["source"].as_str() {
                        work.push(text)
                    }
                }
            }
            let elapsed_ms = (elapsed.as_millis() as u64).max(1);
            observer(performance::Attempt {
                stage,
                work,
                actual: report.map(|r| forecast::Actual {
                    input: r.input,
                    output: r.output,
                    cached: r.cached,
                    ms: elapsed_ms,
                }),
                // Rebuilding a subset is another paid call, even if its
                // very first HTTP attempt succeeded. The ledger separately
                // tracks transport retries and these additional requests.
                retry: retry || self.repair,
                throttled,
                success: status.is_none() && response.is_ok(),
                elapsed_ms,
            });
        }
        if let Some(error) = status {
            return Err(error);
        }
        response
    }

    // Only expose our own errors and numeric status codes. Proprietary services
    // can reflect the entire request (including credentials) in an error body.
    fn send(
        &self,
        body: &Value,
        status: &mut Option<Failure>,
        throttled: &mut bool,
    ) -> Result<Value, Failure> {
        use Failure::{Fatal, Transient};
        let mut request = self
            .client
            .post(self.endpoint.clone())
            .timeout(self.timeout)
            .json(body);
        if !self.api_key.is_empty() {
            request = request.bearer_auth(&self.api_key);
        }
        let response = request.send().map_err(|e| {
            if e.is_timeout() {
                Transient(TIMEOUT.into(), Duration::ZERO)
            } else if self.circuit.is_some() && e.is_connect() {
                Transient("无法连接模型服务，请检查地址和网络".into(), Duration::ZERO)
            } else {
                Fatal("无法连接模型服务，请检查地址和网络".into())
            }
        })?;
        let bad_request = response.status().as_u16() == 400;
        if !response.status().is_success() {
            *throttled = response.status().as_u16() == 429;
            *status = Some(status_error(&response, self.circuit.is_some()));
        }
        let mut bytes = Vec::new();
        response
            .take(MAX_BODY + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| {
                let request_error = e
                    .get_ref()
                    .and_then(|err| err.downcast_ref::<reqwest::Error>());
                if e.kind() == ErrorKind::TimedOut
                    || request_error.is_some_and(reqwest::Error::is_timeout)
                {
                    Transient(TIMEOUT.into(), Duration::ZERO)
                } else if self.circuit.is_some() {
                    Transient("读取模型响应失败".into(), Duration::ZERO)
                } else {
                    Fatal("读取模型响应失败".into())
                }
            })?;
        if bytes.len() as u64 > MAX_BODY {
            return Err(Fatal("模型响应过大（上限 1 MiB）".into()));
        }
        let response = match serde_json::from_slice(&bytes) {
            Ok(value) => value,
            // Only the recoverable desktop path can isolate malformed 2xx
            // output. HTTP, transport, storage and budget failures stay fatal.
            Err(_) if self.deferred.is_some() && status.is_none() => Value::Null,
            Err(_) => return Err(Fatal("模型服务返回了无效 JSON".into())),
        };
        // Quota exhaustion may share status 429 with transient rate limits.
        // Match only structured error codes, never forward response details.
        if *throttled
            && ["code", "type"].iter().any(|&key| {
                matches!(
                    response["error"][key].as_str(),
                    Some(
                        "insufficient_quota"
                            | "insufficient_balance"
                            | "billing_hard_limit_reached"
                    )
                )
            })
        {
            *throttled = false;
            *status = Some(Fatal(
                "模型服务额度不足（HTTP 429），请核对账户余额与用量上限。".into(),
            ));
        }
        // Only a structured filter code can explain a 400 this way.
        if bad_request && filter_code(&response) {
            *status = None;
        }
        Ok(response)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Answers {
    Strict,
    Partial,
    Recover,
}

impl Translator for OpenAiTranslator {
    fn translate(&mut self, batch: &[Entry]) -> Result<Vec<String>, String> {
        self.translate_cancellable(batch, &|| false)
    }

    fn translate_cancellable(
        &mut self,
        batch: &[Entry],
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<String>, String> {
        self.translate_items(batch, None, None, Answers::Strict, cancelled)
            .and_then(require_translations)
    }
}

fn item(id: usize, source: &str, kind: droplingo_core::Kind, speaker: Option<&str>) -> Value {
    let mut row = json!({"id": id, "source":source, "kind":format!("{kind:?}")});
    if let Some(speaker) = speaker {
        row["speaker"] = json!(speaker);
    }
    row
}

impl OpenAiTranslator {
    pub fn direct_generation(mut self, enabled: bool) -> Self {
        self.direct = enabled;
        self
    }

    pub fn with_variant(mut self, variant: prompts::Variant) -> Self {
        self.variant = variant;
        self
    }

    pub fn contextual(
        &self,
        batch: &[Entry],
        context: &Value,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<String>, String> {
        self.translate_items(batch, Some(context), None, Answers::Strict, cancelled)
            .and_then(require_translations)
    }

    /// Only the task runner may recover missing translations by original ID.
    /// Never expose a blank to patch generation or accept ambiguous responses.
    pub fn partial_contextual(
        &self,
        batch: &[Entry],
        context: &Value,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<String>, String> {
        self.task_lines(batch, context, None, cancelled)
            .and_then(require_translations)
    }

    pub fn review(
        &self,
        batch: &[Entry],
        context: &Value,
        draft: &[String],
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<String>, String> {
        self.task_lines(batch, context, Some(draft), cancelled)
            .and_then(require_translations)
    }

    /// None identifies an explicit refusal. Only initial translation accepts
    /// missing rows as Some("") for the runner's one incomplete-output retry.
    pub fn task_lines(
        &self,
        batch: &[Entry],
        context: &Value,
        draft: Option<&[String]>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<Option<String>>, String> {
        let mode = if draft.is_some() {
            Answers::Strict
        } else {
            Answers::Partial
        };
        self.translate_items(batch, Some(context), draft, mode, cancelled)
    }

    /// Per-row recovery for the desktop task runner. Empty strings identify
    /// invalid or omitted answers, None signals an explicit model refusal.
    pub fn recoverable_lines(
        &self,
        batch: &[Entry],
        context: &Value,
        draft: Option<&[String]>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<Option<String>>, String> {
        self.resilient_lines(context, cancelled, |client| {
            client.translate_items(batch, Some(context), draft, Answers::Recover, cancelled)
        })
    }

    fn translate_items(
        &self,
        batch: &[Entry],
        context: Option<&Value>,
        draft: Option<&[String]>,
        mode: Answers,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<Option<String>>, String> {
        if draft.is_some_and(|d| d.len() != batch.len()) {
            return Err("复查草稿数量与原文不符。".into());
        }
        if batch.is_empty() {
            return Ok(Vec::new());
        }
        let mut items: Vec<_> = batch
            .iter()
            .enumerate()
            .map(|(id, entry)| {
                let mut row = item(id, &entry.source, entry.kind, entry.speaker.as_deref());
                if let Some(drafts) = draft {
                    row["draft"] = json!(drafts[id]);
                }
                row
            })
            .collect();
        let mut prompt = prompts::translation(
            self.variant,
            batch,
            context.unwrap_or(&Value::Null),
            draft.is_some(),
        );
        let recovery = mode == Answers::Recover;
        let repair = recovery && context.is_some_and(|c| c["repair"] == true);
        let maps = if recovery && context.is_some_and(|c| c["protectControls"] == true) {
            // Masking may hide a pasted key from the final wire-level check.
            // Check the original sources and drafts before replacing controls.
            for item in &items {
                self.check_secret(item)?;
            }
            protect::apply(batch, draft, &mut items)?
        } else {
            Vec::new()
        };
        // A protected batch and the next plain one should have the same
        // system prefix. Leave very small windows room for the source.
        let stable = recovery
            && self.variant == prompts::Variant::D
            && context.is_some_and(|c| {
                c["protectControls"] == true && c["budget"].as_u64().is_some_and(|n| n >= 2048)
            });
        if !maps.is_empty() || stable {
            prompt.push_str(protect::INSTRUCTION);
        }
        let mut data = json!({"items":items});
        if let Some(context) = context {
            data["context"] = context.clone();
            if repair {
                prompt.push_str(protect::REPAIR);
            } else if mode != Answers::Strict && context["preserveDigits"] == true {
                prompt.push_str("\n本次为补译。所有阿拉伯数字须逐个原样保留，重复次数也要一致，不能写成中文数字或省略。");
            }
            data["task"] = json!(if draft.is_some() && context["polish"] == true {
                "polish"
            } else if draft.is_some() {
                "review"
            } else {
                "translate"
            });
            if let Some(c) = data["context"].as_object_mut() {
                c.remove("mode");
                c.remove("examples");
                c.remove("preserveDigits");
                c.remove("protectControls");
                c.remove("repair");
            }
            if self.variant == prompts::Variant::D
                && matches!(context["mode"].as_str(), Some("quality" | "fast"))
            {
                compact_branch(&mut data["context"], batch.len());
                compact_items(&mut data, batch);
            }
            if let Err(error) = fit_budget(&prompt, &mut data) {
                // A longer marker prompt may no longer fit a preplanned batch.
                // Let the runner split it, never submit clipped or unmasked rows.
                if repair || !maps.is_empty() {
                    return Ok(vec![Some(String::new()); batch.len()]);
                }
                return Err(error);
            }
        }
        let Some(output) = self.complete_or_refuse(&prompt, data, cancelled)? else {
            return Ok(vec![None; batch.len()]);
        };
        let mut texts = match parse_translations(&output, batch.len(), mode) {
            Ok(rows) => rows,
            Err(_) if recovery => return Ok(rejected_group(&output, batch.len())),
            Err(error) => return Err(error),
        };
        if let Some(context) = context {
            for (id, (entry, text)) in batch.iter().zip(&mut texts).enumerate() {
                let Some(text) = text else { continue };
                if recovery {
                    if let Some(map) = maps.get(id) {
                        *text = map.restore(text).unwrap_or_default();
                    }
                    if droplingo_core::validate(&entry.source, text).is_err() {
                        text.clear();
                    }
                } else if mode == Answers::Partial && context["preserveDigits"] != true {
                    if !text.is_empty() && !droplingo_core::validate_partial(&entry.source, text)? {
                        text.clear();
                    }
                } else {
                    droplingo_core::validate(&entry.source, text)?;
                }
            }
        }
        Ok(texts)
    }

    fn complete(
        &self,
        prompt: &str,
        data: Value,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Value, String> {
        self.complete_or_refuse(prompt, data, cancelled)?
            .ok_or_else(|| REFUSED.into())
    }

    fn complete_or_refuse(
        &self,
        prompt: &str,
        data: Value,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Option<Value>, String> {
        // A user can paste a key inside custom instructions or a glossary. It
        // must not become translation data or part of a stored model result.
        self.check_secret(&data)?;
        let mut body = json!({
            "model": self.model,
            "stream": false,
            "messages": [
                {"role": "system", "content": prompt},
                {"role": "user", "content": if self.trial.as_ref().is_some_and(|t|t.legacy_order){data.to_string()}else{context::wire(&data)}}
            ]
        });
        if self.direct {
            body["thinking"] = json!({"type":"disabled"});
        }
        let task = data["task"].as_str().unwrap_or("translate");
        if let Some(trial) = &self.trial {
            return trial.submit(self, task, body).map(Some);
        }
        if self.meter.as_ref().is_some_and(|m| m.limited(self.repair)) {
            body["max_tokens"] = json!(usage::MAX_OUTPUT);
        }
        let mut attempts = 0;
        let limit = self.circuit.as_ref().map_or(3, circuit::Circuit::attempts);
        loop {
            if cancelled() {
                return Err(droplingo_core::CANCELLED.into());
            }
            let permit = self
                .circuit
                .as_ref()
                .map(|c| c.enter(cancelled))
                .transpose()?;
            let response = self.request(&body, attempts > 0, task, Some(&data));
            attempts += 1;
            if cancelled() {
                return Err(droplingo_core::CANCELLED.into());
            }
            match response {
                Ok(bytes) => {
                    if let Some(permit) = permit {
                        if let Some(status) = &self.deferred {
                            status.hold(permit);
                        } else {
                            permit.report(circuit::Event::Good)?;
                        }
                    }
                    if refused_response(&bytes) {
                        return Ok(None);
                    }
                    let output = match parse_output(&bytes) {
                        Ok(value) => value,
                        Err(_) if self.deferred.is_some() && bytes["error"].is_null() => {
                            Value::Null
                        }
                        Err(error) => return Err(error),
                    };
                    self.check_secret(&output)?;
                    return Ok(Some(output));
                }
                Err(Failure::Fatal(e)) => {
                    if let Some(permit) = permit.filter(|_| e != usage::REPAIR_LIMIT) {
                        permit.report(circuit::Event::Halt(e.clone()))?;
                    }
                    return Err(e);
                }
                Err(Failure::Transient(e, retry_after)) => {
                    if let Some(permit) = permit {
                        permit.report(if retry_after > Duration::from_secs(5) {
                            circuit::Event::Wait(retry_after)
                        } else {
                            circuit::Event::Failed
                        })?;
                    }
                    if attempts >= limit {
                        return Err(e);
                    }
                    let delay = Duration::from_millis(250 << (attempts - 1).min(4));
                    let until = Instant::now() + delay.max(retry_after);
                    while let Some(left) = until.checked_duration_since(Instant::now()) {
                        if cancelled() {
                            return Err(droplingo_core::CANCELLED.into());
                        }
                        thread::sleep(left.min(Duration::from_millis(50)));
                    }
                }
            }
        }
    }

    fn check_secret(&self, data: &Value) -> Result<(), String> {
        // Short placeholder keys such as "1" can occur in normal dialogue.
        if self.api_key.len() < 8 {
            return Ok(());
        }
        match data {
            Value::String(s) if s.contains(&self.api_key) => {
                Err("模型数据包含 API 密钥，已拒绝使用".into())
            }
            Value::Object(map) => map.values().try_for_each(|v| self.check_secret(v)),
            Value::Array(items) => items.iter().try_for_each(|v| self.check_secret(v)),
            _ => Ok(()),
        }
    }
}

// Keep the source, draft, speaker and every identifier at their original
// positions. Only collapse strictly identical metadata in the model message.
fn compact_items(data: &mut Value, batch: &[Entry]) {
    if batch.len() < 3 {
        return;
    }
    if data["context"].get("kind").is_none() && batch.iter().all(|e| e.kind == batch[0].kind) {
        data["context"]["kind"] = data["items"][0]["kind"].clone();
        if let Some(items) = data["items"].as_array_mut() {
            for item in items.iter_mut().filter_map(Value::as_object_mut) {
                item.remove("kind");
            }
        }
    }
    let Some(issues) = data["context"].get("issues").and_then(Value::as_array) else {
        return;
    };
    if issues.len() != batch.len()
        || !issues.iter().enumerate().all(|(i, x)| {
            x["id"] == i && x.get("reason").is_some() && x.as_object().is_some_and(|o| o.len() == 2)
        })
    {
        return;
    }
    let mut grouped: Vec<Value> = Vec::new();
    for issue in issues {
        if let Some(found) = grouped.iter_mut().find(|x| x["reason"] == issue["reason"]) {
            if let Some(ids) = found["ids"].as_array_mut() {
                ids.push(issue["id"].clone());
            } else {
                *found = json!({"reason":issue["reason"],"ids":[found["id"],issue["id"]]});
            }
        } else {
            grouped.push(issue.clone());
        }
    }
    data["context"]["issues"] = Value::Array(grouped);
}

// The planner keeps per-item branches for editing and reuse. A request can
// carry the common branch once, without dropping any route-specific notes.
// Do not fold alternatives for ambiguous keys or unlinked dynamic items.
fn compact_branch(context: &mut Value, count: usize) {
    let Some(routes) = context.get("routes").and_then(Value::as_array) else {
        return;
    };
    if routes.len() != count || count < 3 || context.get("branch").is_some() {
        return;
    }
    let Some(branch) = routes[0]["branch"].as_u64().filter(|&b| b != 0) else {
        return;
    };
    if !routes
        .iter()
        .enumerate()
        .all(|(i, r)| r["branch"] == branch && r["id"] == i)
    {
        return;
    }
    let bare = |r: &Value| r.as_object().is_some_and(|o| o.len() == 2);
    if routes.iter().filter(|r| bare(r)).take(2).count() != 2 {
        return;
    }
    context["branch"] = json!(branch);
    if let Some(rows) = context["routes"].as_array_mut() {
        rows.retain(|r| !bare(r));
    }
}

/// Draft length is unknown while planning. Recheck the actual serialized
/// message before submission and drop optional context before rejecting it.
/// Never clip a source, draft, chosen term or custom instruction.
fn fit_budget(prompt: &str, data: &mut Value) -> Result<(), String> {
    let Some(limit) = data["context"]
        .as_object_mut()
        .and_then(|c| c.remove("budget"))
        .and_then(|v| v.as_u64())
    else {
        return Ok(());
    };
    let available = (limit as usize).saturating_sub(context::tokens(prompt));
    let fits = |v: &Value| context::tokens(&context::wire(v)) <= available;
    if fits(data) {
        return Ok(());
    }
    if let Some(ctx) = data["context"].as_object_mut() {
        ctx.remove("references");
    }
    if fits(data) {
        return Ok(());
    }
    let ctx = &mut data["context"];
    if let Some(obj) = ctx.as_object_mut() {
        obj.remove("world");
        obj.remove("chapter");
    }
    for (array, keys) in [
        ("routes", &["summary", "voice", "after", "memory"][..]),
        ("terms", &["note"]),
        ("core", &["note"]),
        ("routes", &["before", "name"]),
    ] {
        if let Some(rows) = data["context"][array].as_array_mut() {
            for row in rows.iter_mut().filter_map(Value::as_object_mut) {
                for key in keys {
                    row.remove(*key);
                }
            }
        }
        if fits(data) {
            return Ok(());
        }
    }
    Err("本批正文、提示词或复查草稿超过上下文预算，请调高预算或调小批次。".into())
}

fn filter_code(response: &Value) -> bool {
    matches!(
        response["error"]["code"].as_str(),
        Some("content_filter" | "content_policy_violation")
    )
}

fn refused_response(response: &Value) -> bool {
    let choice = &response["choices"][0];
    let reason = &choice["finish_reason"];
    filter_code(response)
        || reason == "content_filter"
        || ((reason.is_null() || reason == "stop")
            && choice["message"]["refusal"]
                .as_str()
                .is_some_and(|s| !s.trim().is_empty()))
}

fn parse_output(response: &Value) -> Result<Value, String> {
    let choice = &response["choices"][0];
    if !choice["finish_reason"].is_null() && choice["finish_reason"] != "stop" {
        return Err("模型未正常完成翻译，请检查输出长度限制".into());
    }
    let content = choice["message"]["content"]
        .as_str()
        .ok_or("模型响应缺少正文")?;
    // Only unwrap a single complete JSON fence. Never scrape a value out of
    // explanatory text or concatenate multiple model answers.
    let content = content.trim();
    let payload = content
        .strip_prefix("```json\n")
        .or_else(|| content.strip_prefix("```json\r\n"))
        .and_then(|s| s.strip_suffix("\n```"))
        .unwrap_or(content);
    serde_json::from_str(payload).map_err(|_| "模型正文不是有效 JSON".into())
}

const MISSING_ITEMS: &str = "模型返回的译文数量与原文不符";
const EMPTY_TEXT: &str = "模型返回了空译文或无效的译文类型";
pub fn incomplete_response(message: &str) -> bool {
    matches!(message, MISSING_ITEMS | EMPTY_TEXT)
}

fn require_translations(rows: Vec<Option<String>>) -> Result<Vec<String>, String> {
    rows.into_iter()
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| REFUSED.into())
}

// With duplicate or unusable IDs no translation is trustworthy. Retain
// explicit, well-formed refusals only, so a repair never resubmits them.
fn rejected_group(output: &Value, count: usize) -> Vec<Option<String>> {
    let mut rows = vec![Some(String::new()); count];
    for row in output["translations"].as_array().into_iter().flatten() {
        if row["refused"] == true && row.as_object().is_some_and(|obj| obj.len() == 2) {
            if let Some(id) = row["id"].as_u64().filter(|id| *id < count as u64) {
                rows[id as usize] = None;
            }
        }
    }
    rows
}

fn parse_translations(
    output: &Value,
    count: usize,
    mode: Answers,
) -> Result<Vec<Option<String>>, String> {
    let rows = output["translations"]
        .as_array()
        .ok_or("模型未返回 translations 数组")?;
    if mode == Answers::Strict && rows.len() != count {
        return Err(MISSING_ITEMS.into());
    }
    let mut translations = vec![Some(String::new()); count];
    let mut seen = vec![false; count];
    for row in rows {
        let id = row["id"]
            .as_u64()
            .filter(|id| *id < count as u64)
            .ok_or("模型返回的译文编号无效")? as usize;
        if seen[id] {
            return Err("模型返回了重复的译文编号".into());
        }
        seen[id] = true;
        if let Some(refused) = row.get("refused") {
            if refused != true || !row.as_object().is_some_and(|obj| obj.len() == 2) {
                return Err("模型返回的拒译标记无效。".into());
            }
            translations[id] = None;
            continue;
        }
        let Some(text) = row["text"].as_str() else {
            if mode == Answers::Recover {
                continue;
            }
            return Err("模型返回了无效的译文类型".into());
        };
        translations[id] = Some(if text.trim().is_empty() {
            if mode == Answers::Strict {
                return Err(EMPTY_TEXT.into());
            }
            String::new()
        } else {
            text.to_owned()
        });
    }
    Ok(translations)
}

#[cfg(test)]
mod defaults {
    use super::*;
    #[test]
    fn only_the_validated_route_uses_direct_generation() {
        for (url, model, expected) in [
            (
                "https://open.bohrium.com/v1",
                "deepseek-v4.1-flash-1214",
                true,
            ),
            (
                "https://not-open.bohrium.com/v1",
                "deepseek-v4.1-flash-1214",
                false,
            ),
            ("https://open.bohrium.com/v1", "other-model", false),
            (
                "http://127.0.0.1:9000/v1",
                "deepseek-v4.1-flash-1214",
                false,
            ),
        ] {
            let t =
                OpenAiTranslator::new(url, model, "placeholder", Duration::from_secs(15)).unwrap();
            assert_eq!(t.direct, expected);
        }
    }
}
