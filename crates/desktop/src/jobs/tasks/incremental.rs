//! Incremental translation is an explicit import. Only exact, validated source
//! matches can become patch text. Similarity is for labels and optional hints.
use super::*;
use crate::store::{
    memory::{self, Inherited, MemorySource, PastRow, Snapshot},
    StartPolicy,
};

#[derive(Default, Serialize)]
pub struct Breakdown {
    reusable: usize,
    review: usize,
    modified: usize,
    added: usize,
    removed: usize,
    protected: usize,
    total: usize,
}

#[derive(Serialize)]
pub struct Preview {
    #[serde(flatten)]
    counts: Breakdown,
    options: Options,
}

fn digest_text(hash: &mut Sha256, field: &str) {
    hash.update(field.len().to_le_bytes());
    hash.update(field.as_bytes());
}

fn identity(hash: &mut Sha256, entry: &Entry) {
    hash.update([entry.kind as u8]);
    digest_text(hash, &entry.file);
    digest_text(hash, entry.speaker.as_deref().unwrap_or_default());
}

// Numeric branch IDs are offsets into the scan. Local ordinals and menu
// captions survive additions to earlier chapters without merging siblings.
// Include *all* uses of each patch key, not just its first occurrence.
pub(super) fn stamps(s: &Selection, stop: &dyn Fn() -> bool) -> Result<Vec<String>, String> {
    let mut ids = HashMap::with_capacity(s.count);
    let mut stamps = vec![String::new(); s.count];
    let mut ordinals = HashMap::<(&str, &str), usize>::new();
    let mut routes = HashMap::new();
    for (i, (e, scene)) in s.entries.iter().zip(s.scenes.iter()).enumerate() {
        if i % 1024 == 0 && stop() {
            return Err(CANCELLED.into());
        }
        let next = ids.len();
        let id = *ids.entry(e.source.as_str()).or_insert(next);
        let mut hash = Sha256::new();
        hash.update(b"translation-context-v1");
        identity(&mut hash, e);
        digest_text(&mut hash, &scene.name);
        if !matches!(e.kind, Kind::Interface | Kind::Character) {
            let ordinal = routes.entry(scene.branch).or_insert_with(|| {
                let n = ordinals.entry((&e.file, &scene.name)).or_default();
                *n += 1;
                *n
            });
            hash.update(ordinal.to_le_bytes());
            if let Some(head) = scene.branch.checked_sub(1).and_then(|j| s.entries.get(j)) {
                if head.kind == Kind::Choice {
                    digest_text(&mut hash, &head.source);
                }
            }
            let mut cursor = scene.previous;
            for _ in 0..2 {
                let Some(prev) = cursor else { break };
                let before = &s.entries[prev];
                identity(&mut hash, before);
                digest_text(&mut hash, &before.source);
                cursor = s.scenes[prev].previous;
            }
        }
        let previous = &stamps[id];
        digest_text(&mut hash, previous);
        let kind =
            if e.kind == Kind::Interface && (previous.is_empty() || previous.starts_with("ui:")) {
                "ui"
            } else {
                "text"
            };
        stamps[id] = format!("{kind}:{:x}", hash.finalize());
    }
    if ids.len() != s.count {
        return Err(CHANGED.into());
    }
    Ok(stamps)
}

fn compatible(old: &Options, new: &Options) -> bool {
    old.mode == new.mode
        && old.style == new.style
        && old.prompt == new.prompt
        && old.world == new.world
        && old.terms == new.terms
        && old.rules == new.rules
        && old.examples == new.examples
        && old.review == new.review
        && old.polish == new.polish
        && old.memory == new.memory
        && old.memory_notes == new.memory_notes
        && old.semantic_review == new.semantic_review
        && old.compact_context == new.compact_context
}

fn previous_options(snapshot: &Snapshot, mode: &str) -> Result<Options, String> {
    let saved: StoredOptions<Options> =
        serde_json::from_str(&snapshot.options).map_err(|_| "旧项目的翻译设置无法读取。")?;
    if saved.options.mode != mode {
        return Err("所选翻译记忆与当前档位不符。".into());
    }
    Ok(saved.options)
}

// One-to-one, bounded alignment for display only. Never make a fuzzy match
// an automatic answer, even if just a single number or negation changed.
fn similar(a: &str, b: &str) -> bool {
    if a.len().max(b.len()) > 1536 {
        return false;
    }
    let n = a.chars().count();
    let m = b.chars().count();
    let head = a.chars().zip(b.chars()).take_while(|(x, y)| x == y).count();
    let tail = a
        .chars()
        .rev()
        .zip(b.chars().rev())
        .take(n.min(m) - head)
        .take_while(|(x, y)| x == y)
        .count();
    head + tail >= 3 && (head + tail) * 3 >= n + m
}

fn approved_ui(text: &str) -> bool {
    matches!(
        text,
        "Save"
            | "Load"
            | "Preferences"
            | "Settings"
            | "Main Menu"
            | "Start"
            | "New Game"
            | "Quick Save"
            | "Quick Load"
            | "Skip"
            | "Auto"
            | "History"
            | "Rollback"
            | "Quit"
            | "About"
            | "Language"
            | "Text Speed"
            | "Music Volume"
            | "Sound Volume"
            | "Voice Volume"
            | "Window"
            | "Fullscreen"
            | "セーブ"
            | "ロード"
            | "環境設定"
            | "設定"
            | "スタート"
            | "クイックセーブ"
            | "クイックロード"
            | "スキップ"
            | "オート"
            | "メインメニュー"
            | "バックログ"
            | "フルスクリーン"
    )
}

fn imported(row: &PastRow, protected: bool, changed: bool) -> Option<Inherited> {
    if !protected && crate::store::is_refused(&row.issue) {
        return None;
    }
    let target = row.target.as_ref()?;
    validate(&row.source, target).ok()?;
    Some(Inherited {
        target: target.clone(),
        locked: protected && row.locked,
        manual: protected && row.manual,
        issue: if protected && crate::store::is_refused(&row.issue) {
            preserve_warning(String::new(), &row.issue)
        } else if changed && protected {
            RECHECK_MANUAL.into()
        } else if protected {
            // A later scan can match the new context before a human has
            // acknowledged the change. Recompute all other diagnostics below.
            preserve_warning(String::new(), &row.issue)
        } else {
            String::new()
        },
    })
}

struct Import<'a> {
    s: &'a Selection,
    opt: &'a Options,
    plan: &'a Plan,
    policy: StartPolicy,
}

impl<'a> Import<'a> {
    fn new(
        s: &'a Selection,
        opt: &'a Options,
        plan: &'a Plan,
        stop: &dyn Fn() -> bool,
    ) -> Result<Self, String> {
        Ok(Self {
            s,
            opt,
            plan,
            policy: StartPolicy {
                stamps: stamps(s, stop)?,
                ..Default::default()
            },
        })
    }

    fn compare(&mut self, old: &Snapshot, stop: &dyn Fn() -> bool) -> Result<Breakdown, String> {
        let mut counts = Breakdown {
            total: self.s.count,
            ..Default::default()
        };
        let settings_match = (!self.opt.polish || old.finished)
            && compatible(&previous_options(old, &self.opt.mode)?, self.opt);
        let same_scan = old.source == self.s.fingerprint;
        let by_source: HashMap<_, _> = old
            .rows
            .iter()
            .enumerate()
            .map(|(i, r)| (r.source.as_str(), i))
            .collect();
        let current: HashSet<_> = self
            .s
            .unique
            .iter()
            .map(|&i| self.s.entries[i].source.as_str())
            .collect();
        let mut absent: HashSet<_> = old
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| !current.contains(r.source.as_str()))
            .map(|(i, _)| i)
            .collect();
        let mut anchor = 0;
        for (id, &index) in self.s.unique.iter().enumerate() {
            if id % 1024 == 0 && stop() {
                return Err(CANCELLED.into());
            }
            let entry = &self.s.entries[index];
            let scene = &self.s.scenes[index].name;
            let speaker = entry.speaker.as_deref().unwrap_or("");
            if let Some(&pos) = by_source.get(entry.source.as_str()) {
                anchor = pos + 1;
                let prior = &old.rows[pos];
                let protected = self.opt.mode == "expert" && (prior.locked || prior.manual);
                let stable = prior.scene == *scene
                    && prior.speaker == speaker
                    && prior.ambiguous == self.plan.ambiguous(id)
                    && (prior.stamp == self.policy.stamps[id]
                        || (prior.stamp.is_empty() && same_scan && prior.id == id));
                if protected || (stable && settings_match) {
                    if let Some(hit) = imported(prior, protected, !stable) {
                        counts.reusable += 1;
                        counts.protected += usize::from(protected);
                        self.policy.inherited.insert(id, hit);
                        continue;
                    }
                }
                counts.review += 1;
                continue;
            }
            let nearby = (anchor.saturating_sub(2)..(anchor + 6).min(old.rows.len()))
                .filter(|p| absent.contains(p))
                .filter(|&p| {
                    let row = &old.rows[p];
                    row.scene == *scene
                        && row.speaker == speaker
                        && similar(&entry.source, &row.source)
                })
                .min_by_key(|p| p.abs_diff(anchor));
            if let Some(pos) = nearby {
                absent.remove(&pos);
                counts.modified += 1;
                anchor = pos + 1;
                let prior = &old.rows[pos];
                if self.opt.references
                    && self.opt.mode == "expert"
                    && !prior.ambiguous
                    && !self.plan.ambiguous(id)
                    && prior.stamp == self.policy.stamps[id]
                    && matches!(entry.kind, Kind::Dialogue | Kind::Narration)
                {
                    if let Some(translation) = imported(prior, false, false) {
                        self.policy
                            .references
                            .insert(id, (prior.source.clone(), translation.target));
                    }
                }
            } else {
                counts.added += 1;
            }
        }
        counts.removed = absent.len();
        Ok(counts)
    }

    fn preserve(&mut self, old: &Snapshot) {
        let protected: HashMap<_, _> = old
            .rows
            .iter()
            .filter(|r| r.manual || r.locked)
            .map(|r| (r.source.as_str(), r))
            .collect();
        for (id, &index) in self.s.unique.iter().enumerate() {
            if let Some(&row) = protected.get(self.s.entries[index].source.as_str()) {
                if let Some(hit) = imported(row, true, row.stamp != self.policy.stamps[id]) {
                    self.policy.inherited.insert(id, hit);
                }
            }
        }
    }

    fn public_ui(&mut self, w: &Workspace) -> Result<(), String> {
        if !self.opt.shared_ui
            || !self.opt.reuse
            || !self.opt.rules.is_empty()
            || !self.opt.prompt.is_empty()
        {
            return Ok(());
        }
        let mut candidates = HashMap::new();
        for (id, &i) in self.s.unique.iter().enumerate() {
            let e = &self.s.entries[i];
            if e.kind == Kind::Interface
                && self.policy.stamps[id].starts_with("ui:")
                && !self.plan.ambiguous(id)
                && approved_ui(&e.source)
                && !self.policy.inherited.contains_key(&id)
                && !self.opt.terms.iter().any(|t| e.source.contains(&t.source))
            {
                candidates.insert(e.source.clone(), id);
            }
        }
        if candidates.is_empty() {
            return Ok(());
        }
        let sources = candidates.keys().cloned().collect::<Vec<_>>();
        for (source, target) in memory::interfaces(&w.root, &self.opt.mode, &sources)? {
            if let Some(&id) = candidates.get(&source) {
                if source != target && validate(&source, &target).is_ok() {
                    self.policy.inherited.insert(
                        id,
                        Inherited {
                            target,
                            locked: false,
                            manual: false,
                            issue: String::new(),
                        },
                    );
                }
            }
        }
        Ok(())
    }
}

pub(super) fn policy(
    w: &Workspace,
    store: &Store,
    s: &Selection,
    opt: &Options,
    plan: &Plan,
    intent: Intent,
    stop: &dyn Fn() -> bool,
) -> Result<StartPolicy, String> {
    let mut import = Import::new(s, opt, plan, stop)?;
    let importing = intent != Intent::Refresh && !opt.memory_source.is_empty() && opt.reuse;
    if importing {
        let snapshot = memory::load(&w.root, &opt.memory_source, &opt.mode)?;
        import.compare(&snapshot, stop)?;
    }
    if intent != Intent::Refresh {
        import.public_ui(w)?;
    }
    if opt.mode == "expert" {
        import.policy.keep_locked = true;
        if let Some(local) = store.snapshot()? {
            if intent != Intent::Refresh || local.source != s.fingerprint {
                import.preserve(&local);
            }
        }
        // A fully inherited draft can be published without running a model.
        // Recompute review flags here too, including conflicts in the new cast.
        let translated: HashMap<_, _> = import
            .policy
            .inherited
            .iter()
            .map(|(&id, row)| (id, row.target.clone()))
            .collect();
        let fixed: HashSet<_> = opt.terms.iter().map(|t| t.source.as_str()).collect();
        for (&id, row) in &mut import.policy.inherited {
            let e = &s.entries[plan.unique[id]];
            let issue = with_names(
                plan,
                id,
                e,
                &row.target,
                fixed.contains(e.source.as_str()),
                &translated,
            );
            row.issue = preserve_warning(issue, &row.issue);
        }
    }
    import.policy.refresh = intent == Intent::Refresh;
    if stop() {
        return Err(CANCELLED.into());
    }
    Ok(import.policy)
}

fn check_mode(mode: &str) -> Result<(), String> {
    if MODES.contains(&mode) {
        Ok(())
    } else {
        Err("未知翻译模式。".into())
    }
}

impl Jobs {
    pub fn memory_sources(&self, w: &Workspace, mode: &str) -> Result<Vec<MemorySource>, String> {
        check_mode(mode)?;
        let selected = self.selection.lock().map_err(|_| "请重新打开应用。")?;
        memory::list(&w.root, &selected.as_ref().ok_or(NO_GAME)?.directory, mode)
    }

    pub fn forget_memory(&self, w: &Workspace, mode: &str, id: &str) -> Result<(), String> {
        check_mode(mode)?;
        let _selected = self.exclusive()?;
        memory::forget(&w.root, id, mode)
    }

    pub fn memory_preview(&self, w: &Workspace, mode: &str, id: &str) -> Result<Preview, String> {
        check_mode(mode)?;
        let selected = self.selection.lock().map_err(|_| "请重新打开应用。")?;
        let s = selected.as_ref().filter(|s| s.count > 0).ok_or(NO_GAME)?;
        self.cancellable(CANCELLED, |stop| {
            let prior = memory::load(&w.root, id, mode)?;
            let mut options = previous_options(&prior, mode)?;
            options.memory_notes.clear();
            options.memory_source = id.to_string();
            options.reuse = true;
            options.references = false;
            config(&options, false)?;
            let plan = Plan::for_editing(&s.entries, &s.scenes, &options, stop)?;
            let mut import = Import::new(s, &options, &plan, stop)?;
            let counts = import.compare(&prior, stop)?;
            Ok(Preview { counts, options })
        })
    }
}
