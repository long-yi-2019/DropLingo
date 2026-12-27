//! Durable desktop tasks. A selected path, its scan and its patch revision
//! remain under the same lock during model calls and publication.
mod editor;
mod prediction;
pub use prediction::{Calibration, Forecast};
pub mod display;
mod incremental;
pub mod integrity;
pub(super) mod live;
pub use live::PreviewLine;
pub mod patches;
pub use droplingo_model::usage::{Policy, Usage};
pub use incremental::Preview;
mod run;
pub use crate::store::recovery::Recovery;
mod sampling;
mod schedule;

use super::*;
use crate::store::{Seed, Status, Store, Update};
use droplingo_core::{validate, Kind};
use droplingo_model::{prompts::VERSION as PROMPT_VERSION, OpenAiTranslator, Plan};
pub use droplingo_model::{
    rules::{Rule, RuleSet},
    Options, Term,
};
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};

const MODES: [&str; 3] = ["fast", "quality", "expert"];
const NO_TASK: &str = "找不到对应的本地任务，请重新开始。";
const INCOMPATIBLE: &str = "原文、模型、提示词模板或翻译设置已改变，请重新开始。";

// Keep the template revision inside the signed SQLite options JSON. V0.4
// rows have no such field, so their drafts are still readable as-is.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredOptions<T> {
    prompt_version: Option<String>,
    #[serde(flatten)]
    options: T,
}

fn encode_options(options: &Options) -> Result<String, String> {
    serde_json::to_string(&StoredOptions {
        prompt_version: Some(PROMPT_VERSION.to_owned()),
        options,
    })
    .map_err(|_| "翻译设置无效。".into())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Intent {
    Create,
    Resume,
    Replace,
    Refresh,
}

/// Constructed from the same session as the model. No credential ever
/// crosses the database boundary, including in the identity hash.
pub struct Workspace {
    root: PathBuf,
    provider: String,
    policy: Option<Policy>,
    attempt_limit: Option<u64>,
    direct: bool,
}

impl Workspace {
    pub fn new(root: PathBuf, endpoint: &str, model: &str) -> Self {
        Self {
            root,
            policy: None,
            direct: OpenAiTranslator::default_direct(endpoint, model),
            attempt_limit: None,
            provider: format!("{endpoint}\0{model}"),
        }
    }

    /// Absolute operation-study limit, persisted by the existing game ledger.
    pub fn with_attempt_limit(mut self, cap: u64) -> Self {
        self.attempt_limit = Some(cap);
        self
    }
    pub fn with_policy(mut self, policy: Policy) -> Self {
        self.policy = Some(policy);
        self
    }
    fn signature(&self, options: &str) -> String {
        let mut hash = Sha256::new();
        hash.update(b"DropLingo/tasks/4\0");
        hash.update(self.provider.as_bytes());
        hash.update([0]);
        hash.update(options.as_bytes());
        format!("{:x}", hash.finalize())
    }

    fn replay(
        &self,
        store: &Store,
        options: &Options,
        selection: &Selection,
        enabled: bool,
    ) -> Result<crate::store::reuse::Replay, String> {
        let mut content = options.clone();
        // Scheduling preferences cannot change the output of an identical
        // request and do not invalidate an otherwise usable local answer.
        content.concurrency = 1;
        content.warmup = false;
        content.reuse = false;
        let scope = format!(
            "{}:{}",
            selection.fingerprint,
            self.signature(&encode_options(&content)?)
        );
        store.replay(scope, enabled && options.reuse)
    }

    fn open(&self, selection: &Selection, mode: &str) -> Result<Store, String> {
        if !MODES.contains(&mode) {
            return Err("未知翻译模式。".into());
        }
        Store::open(&self.root, &selection.directory, mode)
    }

    fn view(&self, selection: &Selection, status: Status) -> Result<Task, String> {
        let stored: StoredOptions<Options> = serde_json::from_str(&status.options)
            .map_err(|_| "本地任务配置无法读取，请清除该任务。")?;
        let source_matches =
            status.source == selection.fingerprint && status.total == selection.count;
        let prompt_matches = stored.prompt_version.as_deref() == Some(PROMPT_VERSION);
        Ok(Task {
            compatible: source_matches
                && prompt_matches
                && self.signature(&status.options) == status.signature,
            options: stored.options,
            prompt_version: stored.prompt_version,
            prompt_matches,
            source_matches,
            usage: status.usage,
            reused: status.reused,
            done: status.done,
            total: status.total,
            flagged: status.flagged,
            refused: status.refused,
            recovery: status.recovery,
            corrected: status.corrected,
            stage: status.stage,
            stage_done: status.stage_done,
            stage_total: status.stage_total,
            installed: status.installed && selection.revision.is_some() && source_matches,
            calibration: false,
            forecast: None,
            warnings: Vec::new(),
        })
    }

    fn state(&self, selection: &Selection, store: &Store) -> Result<Task, String> {
        let status = store.status()?.ok_or(NO_TASK)?;
        self.view(selection, status)
    }

    fn expert(&self, selection: &Selection) -> Result<Store, String> {
        self.matching(selection, "expert")
    }

    fn matching(&self, selection: &Selection, mode: &str) -> Result<Store, String> {
        let store = self.open(selection, mode)?;
        if !self.state(selection, &store)?.source_matches {
            return Err(CHANGED.into());
        }
        Ok(store)
    }

    fn prepare(
        &self,
        selection: &Selection,
        options: &Options,
        intent: Intent,
        plan: &Plan,
        stop: &dyn Fn() -> bool,
    ) -> Result<Store, String> {
        let mut store = self.open(selection, &options.mode)?;
        let config = encode_options(options)?;
        let signature = self.signature(&config);
        if plan.unique != selection.unique {
            return Err(CHANGED.into());
        }
        if intent == Intent::Resume {
            let state = store.status()?.ok_or(NO_TASK)?;
            if state.source != selection.fingerprint
                || state.total != selection.count
                || state.options != config
                || state.signature != signature
            {
                return Err(INCOMPATIBLE.into());
            }
        } else {
            let existing = store.status()?;
            if !options.memory_notes.is_empty()
                && existing
                    .as_ref()
                    .is_some_and(|s| s.source != selection.fingerprint)
            {
                return Err("原文已变化，请清除旧的手动记忆再重建。".into());
            }
            if intent == Intent::Create && existing.is_some() {
                return Err("已存在本地任务，请重新选择游戏后继续或确认重建。".into());
            }
            let seeds = plan.unique.iter().enumerate().map(|(id, &index)| {
                let entry = &selection.entries[index];
                Seed {
                    id,
                    source: entry.source.clone(),
                    speaker: entry.speaker.clone().unwrap_or_default(),
                    scene: selection.scenes[index].name.clone(),
                    ambiguous: plan.ambiguous(id),
                }
            });
            let policy = incremental::policy(self, &store, selection, options, plan, intent, stop)?;
            store.start_with_memory(
                &selection.fingerprint,
                &signature,
                &config,
                seeds,
                policy,
                plan.memory_notes(),
            )?;
        }
        Ok(store)
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub recovery: Recovery,
    pub calibration: bool,
    pub forecast: Option<Forecast>,
    pub usage: Usage,
    pub reused: usize,
    pub options: Options,
    pub prompt_version: Option<String>,
    pub prompt_matches: bool,
    pub done: usize,
    pub total: usize,
    pub installed: bool,
    pub flagged: usize,
    pub refused: usize,
    pub corrected: usize,
    pub stage: String,
    pub stage_done: usize,
    pub stage_total: usize,
    pub compatible: bool,
    pub source_matches: bool,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskProgress {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub preview: Vec<PreviewLine>,
    pub recovery: Recovery,
    pub forecast: Option<Forecast>,
    #[serde(skip)]
    batch_id: Option<usize>,
    pub usage: Usage,
    pub reused: usize,
    pub pipeline_done: usize,
    pub pipeline_total: usize,
    pub corrected: usize,
    pub flagged: usize,
    pub done: usize,
    pub total: usize,
    pub checking: bool,
    pub stage: &'static str,
}

impl TaskProgress {
    fn new(done: usize, total: usize, stage: &'static str) -> Self {
        Self {
            done,
            total,
            stage,
            recovery: Recovery::default(),
            forecast: None,
            batch_id: None,
            preview: Vec::new(),
            usage: Usage::default(),
            reused: 0,
            checking: stage == "checking",
            pipeline_done: done,
            pipeline_total: total,
            corrected: 0,
            flagged: 0,
        }
    }
}

#[derive(Serialize)]
pub struct Analysis {
    pub cached: bool,
    pub usage: Usage,
    pub terms: Vec<Term>,
    pub world: String,
}

pub fn check_terms(terms: &[Term]) -> Result<(), String> {
    if terms.len() > 2000 {
        return Err("单个项目至多使用 2000 个术语。".into());
    }
    let mut seen = HashSet::new();
    for t in terms {
        if t.source.trim().is_empty()
            || t.target.trim().is_empty()
            || t.source.chars().count() > 256
            || t.target.chars().count() > 256
            || t.note.chars().count() > 512
            || t.alternatives.len() > 12
            || t.alternatives.iter().any(|s| s.chars().count() > 256)
            || !matches!(t.kind.as_str(), "term" | "character")
            || !seen.insert(t.source.trim())
        {
            return Err("请检查术语表中的空值、重复原文、类型或超长文本。".into());
        }
        validate(&t.source, &t.target).map_err(|e| format!("术语「{}」无效。{e}", t.source))?;
    }
    Ok(())
}

fn review_notice(flagged: usize, refused: usize, warnings: &mut Vec<String>) {
    if refused > 0 {
        warnings.push(format!(
            "{refused} 条模型拒译或格式未修复，暂时保留原文或已有译文，可稍后手动处理。"
        ));
    }
    let flagged = flagged.saturating_sub(refused);
    if flagged > 0 {
        warnings.push(format!(
            "{flagged} 条建议复查，可能涉及多处语境、译名差异或原文未变。同一句原文共用一个译法。"
        ));
    }
}

fn diagnostic(plan: &Plan, id: usize, entry: &Entry, target: &str, fixed: bool) -> String {
    let mut issues = Vec::new();
    if plan.conflict(id, target) {
        issues.push("译名与术语表可能不一致".to_string())
    }
    if !fixed {
        if entry.source == target {
            issues.push("译文与原文相同".into());
        }
        for reason in plan.diagnose(id, entry, target) {
            if !issues.contains(&reason) {
                issues.push(reason);
            }
        }
    }
    issues.join("，")
}

const RECHECK_MANUAL: &str = "语境已变化，请复核手动译文";

fn preserve_warning(mut issue: String, old: &str) -> String {
    if crate::store::is_refused(old) {
        return old.to_owned();
    }
    if old.contains(RECHECK_MANUAL) {
        if !issue.is_empty() {
            issue.push('，');
        }
        issue.push_str(RECHECK_MANUAL);
    }
    issue
}

fn with_names(
    plan: &Plan,
    id: usize,
    e: &Entry,
    target: &str,
    fixed: bool,
    translated: &HashMap<usize, String>,
) -> String {
    let mut issue = diagnostic(plan, id, e, target, fixed);
    if !fixed && plan.inconsistent_name(id, target, translated) {
        if !issue.is_empty() {
            issue.push('，');
        }
        issue.push_str("角色译名与声明不一致");
    }
    issue
}

fn config(options: &Options, expert_only: bool) -> Result<(), String> {
    if !MODES.contains(&options.mode.as_str())
        || (expert_only && options.mode != "expert")
        || !(512..=16384).contains(&options.budget)
        || !(1..=64).contains(&options.batch_size)
        || !(1..=8).contains(&options.concurrency)
        || options.repair_retries > 2
        || !(2..=10).contains(&options.breaker_threshold)
        || options.prompt.chars().count() > 2000
        || options.world.chars().count() > 2000
        || options.style.chars().count() > 80
    {
        return Err("请检查翻译模式、上下文预算、批次、并发数和提示词长度。".into());
    }
    if options.mode == "fast" && (options.polish || options.review)
        || options.mode != "expert" && !options.rules.is_empty()
    {
        return Err("当前档位不支持选定的规则或校对阶段。".into());
    }
    RuleSet::new(&options.rules, &options.terms)?;
    check_terms(&options.terms)
}

impl Jobs {
    pub fn tasks(&self, w: &Workspace) -> Result<Vec<Task>, String> {
        let selected = self.exclusive()?;
        let selection = selected.as_ref().ok_or(NO_GAME)?;
        let mut list = Vec::new();
        if w.root.join("workspaces").is_dir() {
            let mut stamps = None;
            for mode in MODES {
                let mut store = w.open(selection, mode)?;
                if let Some(status) = store.status()? {
                    let task = w.view(selection, status)?;
                    if task.source_matches && store.missing_stamps()? {
                        if stamps.is_none() {
                            stamps = Some(incremental::stamps(selection, &|| false)?);
                        }
                        if let Some(ref data) = stamps {
                            store.bind_stamps(&selection.fingerprint, data)?;
                        }
                    }
                    list.push(task);
                }
            }
        }
        Ok(list)
    }

    pub fn clear_analysis(&self, w: &Workspace) -> Result<bool, String> {
        let selected = self.exclusive()?;
        w.open(selected.as_ref().ok_or(NO_GAME)?, "quality")?
            .clear_analysis()
    }

    pub fn clear_task(&self, w: &Workspace, mode: &str) -> Result<(), String> {
        let selected = self.exclusive()?;
        w.open(selected.as_ref().ok_or(NO_GAME)?, mode)?.clear()
    }

    pub fn get_usage(&self, w: &Workspace) -> Result<Usage, String> {
        let selected = self.selection.lock().map_err(|_| "请重新打开应用。")?;
        let s = selected.as_ref().ok_or(NO_GAME)?;
        if !w.root.join("workspaces").is_dir() {
            return Ok(Usage::default());
        }
        w.open(s, "fast")?.usage()
    }
    pub fn reset_usage(&self, w: &Workspace, expected: &Usage) -> Result<(), String> {
        let selected = self.exclusive()?;
        w.open(selected.as_ref().ok_or(NO_GAME)?, "fast")?
            .reset_usage(expected)
    }

    pub fn analyze(&self, model: &OpenAiTranslator) -> Result<Analysis, String> {
        self.analyze_for(None, model)
    }

    pub fn analyze_for(
        &self,
        w: Option<&Workspace>,
        model: &OpenAiTranslator,
    ) -> Result<Analysis, String> {
        self.analyze_with_cache(w, model, false)
    }

    pub fn analyze_with_cache(
        &self,
        w: Option<&Workspace>,
        model: &OpenAiTranslator,
        force: bool,
    ) -> Result<Analysis, String> {
        let selected = self.exclusive()?;
        let selection = selected.as_ref().filter(|s| s.count > 0).ok_or(NO_GAME)?;
        self.cancellable(CANCELLED, |stop| {
            let game = selection.before_request(stop)?;
            let problem = &selection.compatibility.estimates["quality"].problem;
            if !problem.is_empty() {
                return Err(problem.clone());
            }
            if let Some(w) = w {
                patches::before_request(selection, w, &game)?;
            }
            let mut cache = if let Some(w) = w {
                let store = w.open(selection, "quality")?;
                let scope = w.signature(&format!(
                    "analysis/{PROMPT_VERSION}/{}",
                    selection.fingerprint
                ));
                if !force {
                    if let Some(payload) = store.recommendations(&scope)? {
                        if let Ok((terms, world)) =
                            serde_json::from_str::<(Vec<Term>, String)>(&payload)
                        {
                            if world.chars().count() <= 2000 && check_terms(&terms).is_ok() {
                                if stop() {
                                    return Err(CANCELLED.into());
                                }
                                return Ok(Analysis {
                                    cached: true,
                                    terms,
                                    world,
                                    usage: store.usage()?,
                                });
                            }
                        }
                    }
                }
                Some((store, scope))
            } else {
                None
            };
            let attached = if let Some(w) = w {
                let settings = Options {
                    mode: "quality".into(),
                    ..Options::default()
                };
                w.metered_run(selection, model, &settings, None)?.0
            } else {
                None
            };
            let model = attached.as_ref().unwrap_or(model);
            let (terms, world) = model.analyze(&selection.entries, stop)?;
            check_terms(&terms)?;
            if stop() {
                return Err(CANCELLED.into());
            }
            if let Some((store, scope)) = &mut cache {
                let payload =
                    serde_json::to_string(&(&terms, &world)).map_err(|_| "无法保存分析结果。")?;
                self.begin_analysis_commit()?;
                store.save_recommendations(scope, &payload)?;
            }
            Ok(Analysis {
                cached: false,
                terms,
                world,
                usage: model.usage(),
            })
        })
    }
}

pub trait Brain: Sync {
    // Only a structured provider response can mark a refusal. An empty
    // translation still follows the ordinary missing-item retry policy.
    fn lines(
        &self,
        batch: &[Entry],
        context: &Value,
        draft: Option<&[String]>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<Option<String>>, String> {
        let rows = match draft {
            None => self.translate(batch, context, cancelled),
            Some(text) => self.review(batch, context, text, cancelled),
        }?;
        Ok(rows.into_iter().map(Some).collect())
    }

    fn http(&self) -> Option<&OpenAiTranslator> {
        None
    }
    fn usage(&self) -> Usage {
        self.http()
            .and_then(|m| m.meter())
            .map(|m| m.snapshot())
            .unwrap_or_default()
    }
    fn translate(
        &self,
        batch: &[Entry],
        context: &Value,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<String>, String>;
    fn review(
        &self,
        batch: &[Entry],
        context: &Value,
        draft: &[String],
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<String>, String>;
}

impl Brain for OpenAiTranslator {
    fn lines(
        &self,
        batch: &[Entry],
        context: &Value,
        draft: Option<&[String]>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<Option<String>>, String> {
        self.recoverable_lines(batch, context, draft, cancelled)
    }

    fn http(&self) -> Option<&OpenAiTranslator> {
        Some(self)
    }
    fn translate(
        &self,
        batch: &[Entry],
        context: &Value,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<String>, String> {
        self.partial_contextual(batch, context, cancelled)
    }
    fn review(
        &self,
        batch: &[Entry],
        context: &Value,
        draft: &[String],
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<String>, String> {
        OpenAiTranslator::review(self, batch, context, draft, cancelled)
    }
}
