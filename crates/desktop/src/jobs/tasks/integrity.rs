//! Compare installed keys with the scan and independently observed layouts.
//! The renderer is untrusted. Only a validated index from the current task can
//! become a model input, never a value returned by the renderer or webview.
use super::*;
use crate::replay;
use std::sync::atomic::AtomicU64;

const STALE: &str = "检查结果已过期，请重新检查当前补丁。";
const LIMIT: usize = 12;
static NEXT: AtomicU64 = AtomicU64::new(1);

#[derive(Clone)]
pub(in crate::jobs) struct Ticket {
    nonce: String,
    revision: PatchRevision,
    mode: String,
    ids: Vec<usize>,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Integrity {
    pub display: display::DisplayCoverage,
    pub translation_state: droplingo_core::extract::flow::state::Status,
    pub total: usize,
    pub missing_keys: usize,
    pub supplemental: usize,
    pub uncertain: usize,
    pub fallbacks: usize,
    pub unchecked_fonts: usize,
    pub playback: Option<replay::Report>,
    pub note: String,
    pub unmatched: usize,
    pub repairable: usize,
    pub ticket: String,
}

fn possible_prose(text: &str) -> bool {
    if text.len() > 4096 {
        return false;
    }
    // Ignore tags such as {/i} for classification only. Use the untouched key
    // when matching the installed table and validating a replacement.
    let Ok(ranges) = droplingo_core::control_ranges(text) else {
        return false;
    };
    let mut plain = text.to_owned();
    for range in ranges.into_iter().rev() {
        plain.replace_range(range, " ");
    }
    let text = plain.trim();
    if text.contains(['/', '\\'])
        || text.contains(|c: char| ('\u{3400}'..='\u{9fff}').contains(&c))
            && !text.contains(|c: char| ('\u{3040}'..='\u{30ff}').contains(&c))
    {
        return false;
    }
    text.contains(|c: char| ('\u{3040}'..='\u{30ff}').contains(&c))
        || text
            .split_whitespace()
            .filter(|w| w.chars().any(|c| c.is_ascii_alphabetic()))
            .take(2)
            .count()
            == 2
        || matches!(
            text,
            "Start"
                | "Save"
                | "Load"
                | "Options"
                | "Settings"
                | "Help"
                | "Return"
                | "Back"
                | "Continue"
                | "Quit"
                | "About"
                | "Exit"
                | "Preferences"
        )
}

fn eligible(
    s: &Selection,
    store: &Store,
    state: &Task,
    patch: &droplingo_core::ParsedPatch,
    proposed: &[usize],
) -> Result<Vec<usize>, String> {
    if !state.installed || !state.compatible || state.done != s.count || state.stage != "complete" {
        return Ok(Vec::new());
    }
    let rows = store.translated()?;
    if rows.len() != s.count
        || patch.translations.len() != s.count
        || s.unique
            .iter()
            .enumerate()
            .any(|(id, i)| rows.get(&id) != patch.translations.get(&s.entries[*i].source))
    {
        return Ok(Vec::new());
    }
    let locked = store.locked()?;
    let refused = store.refused_ids()?;
    let manual = store.manual_ids()?;
    Ok(proposed
        .iter()
        .copied()
        .filter(|id| {
            let entry = &s.entries[s.unique[*id]];
            entry.kind != Kind::Character
                && !locked.contains(id)
                && !refused.contains(id)
                && !manual.contains(id)
                && rows.get(id) == Some(&entry.source)
                && !state.options.terms.iter().any(|t| t.source == entry.source)
        })
        .take(LIMIT)
        .collect())
}

impl Jobs {
    pub fn inspect_integrity(
        &self,
        w: Option<&Workspace>,
        mode: Option<&str>,
    ) -> Result<Integrity, String> {
        self.inspect_with(w, mode, replay::run)
    }

    pub(crate) fn inspect_with(
        &self,
        w: Option<&Workspace>,
        mode: Option<&str>,
        run: impl FnOnce(&Game, &dyn Fn() -> bool) -> Result<replay::Report, String>,
    ) -> Result<Integrity, String> {
        let mut selected = self.exclusive()?;
        let s = selected.as_mut().ok_or(NO_GAME)?;
        s.visible = None;
        s.lookup_revision = None;
        s.display_ticket = None;
        self.cancellable("已取消检查。", |stop| {
            if s.count == 0 {
                return Err("当前游戏无法完整扫描，请先处理脚本错误。".into());
            }
            let (game, _) = s.checked(stop)?;
            let patch = game.read_patch()?;
            if s.revision != Some(patch.revision) {
                return Err(CHANGED.into());
            }
            let mut display = display::audit(s, &patch);
            if display.missing > 0 && display.blocked.is_empty() {
                display.ticket = NEXT.fetch_add(1, SeqCst).to_string();
                s.display_ticket = Some((display.ticket.clone(), patch.revision));
            }
            let mut report = Integrity {
                display,
                translation_state: s.compatibility.flow.translation_state(Some(&patch)),
                total: s.count,
                missing_keys: s
                    .unique
                    .iter()
                    .filter(|i| !patch.translations.contains_key(&s.entries[**i].source))
                    .count(),
                supplemental: s.compatibility.supplemental,
                uncertain: s.compatibility.uncertain,
                fallbacks: patch.settings.fallback.len(),
                unchecked_fonts: s.compatibility.unchecked_fonts,
                playback: None,
                note: String::new(),
                unmatched: 0,
                repairable: 0,
                ticket: String::new(),
            };
            if report.translation_state.repairable > 0 {
                s.lookup_revision = Some(patch.revision);
            }
            let mut playback = match run(&game, stop) {
                Ok(result) => result,
                Err(reason) => {
                    report.note = reason;
                    return Ok(report);
                }
            };
            if stop() || game.patch_revision()? != s.revision {
                return Err(CHANGED.into());
            }
            // Treat display observations as hints. Only exact, unambiguous unchanged
            // keys are candidates. Interpolated prose is never uploaded verbatim.
            let mut seen: HashSet<_> = std::mem::take(&mut playback.candidates)
                .into_iter()
                .take(512)
                .filter(|t| possible_prose(t))
                .collect();
            let mut proposed = Vec::new();
            for (id, i) in s.unique.iter().enumerate() {
                let key = &s.entries[*i].source;
                if patch.translations.get(key) == Some(key) && seen.remove(key) {
                    proposed.push(id);
                }
            }
            if let (Some(w), Some(m)) = (w, mode.filter(|m| MODES.contains(m))) {
                if !proposed.is_empty() && report.missing_keys == 0 {
                    if let Ok(store) = w.matching(s, m) {
                        let ids = eligible(s, &store, &w.state(s, &store)?, &patch, &proposed)?;
                        if !ids.is_empty() {
                            report.ticket = NEXT.fetch_add(1, SeqCst).to_string();
                            report.repairable = ids.len();
                            s.visible = Some(Ticket {
                                nonce: report.ticket.clone(),
                                revision: patch.revision,
                                mode: m.into(),
                                ids,
                            });
                        }
                    }
                }
            }
            report.unmatched = seen.len() + proposed.len() - report.repairable;
            report.playback = Some(playback);
            Ok(report)
        })
    }

    /// Only a checked patch revision can be republished. The renderer, model
    /// and webview supply no translation data to this operation.
    pub fn repair_lookups(&self, w: &Workspace, mode: Option<&str>) -> Result<Integrity, String> {
        self.repair_lookups_with(w, mode, replay::run)
    }
    pub(crate) fn repair_lookups_with(
        &self,
        w: &Workspace,
        mode: Option<&str>,
        run: impl FnOnce(&Game, &dyn Fn() -> bool) -> Result<replay::Report, String>,
    ) -> Result<Integrity, String> {
        {
            let mut selected = self.exclusive()?;
            let s = selected.as_mut().ok_or(NO_GAME)?;
            let approved = s.lookup_revision.take().ok_or(STALE)?;
            if Some(approved) != s.revision {
                return Err(STALE.into());
            }
            self.cancellable(CANCELLED, |stop| {
                let (game, _) = s.checked(stop)?;
                if game.patch_revision()? != Some(approved) || stop() {
                    return Err(STALE.into());
                }
                let mut store = w.open(s, "fast")?;
                patches::repair_lookups(s, &game, &mut store)
            })?;
        }
        self.inspect_with(Some(w), mode, run)
    }

    /// A one-use approval covers one bounded pass, followed by the normal
    /// checked publisher. A new pass always requires new observations.
    pub fn repair_visible(
        &self,
        w: &Workspace,
        model: &dyn Brain,
        nonce: &str,
    ) -> Result<usize, String> {
        let mut selected = self.exclusive()?;
        let s = selected.as_mut().ok_or(NO_GAME)?;
        let ticket = s
            .visible
            .take()
            .filter(|t| t.nonce == nonce && Some(t.revision) == s.revision)
            .ok_or(STALE)?;
        self.cancellable(CANCELLED, |stop| {
            let game = s.before_request(stop)?;
            patches::before_request(s, w, &game)?;
            let patch = game.read_patch()?;
            let mut store = w.matching(s, &ticket.mode)?;
            let state = w.state(s, &store)?;
            if patch.revision != ticket.revision
                || eligible(s, &store, &state, &patch, &ticket.ids)? != ticket.ids
            {
                return Err(STALE.into());
            }
            let opt = &state.options;
            let rules = RuleSet::new(&opt.rules, &opt.terms)?;
            let plan = Plan::new_cancellable(&s.entries, &s.scenes, opt, stop)?;
            let (metered, _) = w.metered_run(s, model, opt, None)?;
            let client = metered.as_ref().map_or(model, |m| m as &dyn Brain);
            let mut rows = store.translated()?;
            let mut updates = Vec::new();
            for id in ticket.ids {
                if stop() {
                    return Err(CANCELLED.into());
                }
                let original = &s.entries[s.unique[id]];
                let mut item = original.clone();
                item.source = rules.pre(original)?;
                rows.remove(&id);
                let mut ctx = plan.context(&s.entries, &[id], opt, &rows);
                ctx["repair"] = Value::Bool(true);
                ctx["protectControls"] = Value::Bool(true);
                let response = client.lines(&[item], &ctx, None, stop)?;
                rows.insert(id, original.source.clone());
                let [Some(text)] = response.as_slice() else {
                    continue;
                };
                if validate(&original.source, text).is_err() {
                    continue;
                }
                let target = rules.post(original, text)?;
                if target == original.source
                    || !target.contains(|c: char| ('\u{3400}'..='\u{9fff}').contains(&c))
                    || validate(&original.source, &target).is_err()
                {
                    continue;
                }
                let issue = with_names(&plan, id, original, &target, false, &rows);
                rows.insert(id, target.clone());
                updates.push(Update {
                    id,
                    target,
                    issue,
                    locked: false,
                });
            }
            if stop() {
                return Err(CANCELLED.into());
            }
            if updates.is_empty() {
                return Ok(0);
            }
            if game.patch_revision()? != s.revision {
                return Err(CHANGED.into());
            }
            store.save_auto(&updates, &[], None)?;
            let mut out = self.publish_rows(s, &mut store, rows, stop, || {})?;
            run::mark_published(&mut store, &mut out.warnings);
            Ok(updates.len())
        })
    }
}
