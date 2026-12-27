//! The same publication path handles AI, offline imports, font changes and rollback.
use super::*;
use crate::{
    package::{self, Metadata, Source},
    store::patches::{Backup, Previous, Profile},
};
pub use droplingo_core::fonts::{self, FontCheck, FontInfo, FontSettings};
use droplingo_core::{LookupPlan, ParsedPatch};
use std::collections::BTreeSet;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExportOptions {
    pub author: String,
    pub patch_version: String,
    pub format: String,
    pub terms: Vec<Term>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PatchState {
    pub count: usize,
    pub backups: Vec<Backup>,
    pub can_complete: bool,
    pub can_export: bool,
    pub can_restore: bool,
}
#[derive(Serialize)]
pub struct FontState {
    pub settings: FontSettings,
    pub fonts: Vec<FontInfo>,
}

#[derive(Serialize, Deserialize)]
struct Saved<T = BTreeMap<String, String>> {
    rows: T,
    #[serde(default)]
    lookups: BTreeSet<String>,
    fonts: FontSettings,
    terms: Vec<Term>,
}

fn sample(rows: Option<&BTreeMap<String, String>>) -> String {
    if let Some(rows) = rows {
        let mut text = String::new();
        for t in rows.values() {
            text.push_str(t);
            text.push('\n');
        }
        text
    } else {
        "「如果那天没有遇见你，我的人生会不会变得完全不同呢？」姓名 选项 界面".to_owned()
    }
}

fn resolve(settings: &FontSettings, text: &str) -> Result<FontSettings, String> {
    let mut result = settings.clone();
    let mut auto = None;
    let mut checked = HashSet::new();
    for field in [
        &mut result.dialogue,
        &mut result.name,
        &mut result.choice,
        &mut result.interface,
    ] {
        if field.font == "auto" {
            field.font = auto
                .get_or_insert_with(|| fonts::recommend_font(text))
                .clone();
        }
        if checked.insert(field.font.clone()) {
            fonts::inspect_font(&field.font)?;
        }
    }
    result.validate()?;
    Ok(result)
}

fn current(s: &Selection, game: &Game) -> Result<Option<ParsedPatch>, String> {
    match s.revision {
        Some(expected) => {
            let patch = game.read_patch()?;
            if patch.revision != expected {
                return Err(CHANGED.into());
            }
            Ok(Some(patch))
        }
        None if game.patch_revision()?.is_none() => Ok(None),
        None => Err(CHANGED.into()),
    }
}

fn settings(profile: &Profile, patch: Option<&ParsedPatch>) -> FontSettings {
    if patch.is_none() || patch.is_some_and(|p| profile.revision == p.revision.id()) {
        if let Ok(settings) = serde_json::from_str(&profile.fonts) {
            return settings;
        }
    }
    patch
        .map(|p| p.settings.clone())
        .unwrap_or_else(|| FontSettings::uniform("auto"))
}

pub(super) fn before_request(s: &Selection, w: &Workspace, game: &Game) -> Result<(), String> {
    let preview = *s.compatibility.preview.as_ref().map_err(Clone::clone)?;
    Game::check_space(&w.root, preview.saturating_mul(4).saturating_add(1 << 20))?;
    let profile = w.open(s, "fast")?.patch_profile()?;
    let old = current(s, game)?;
    let prefs = settings(&profile, old.as_ref());
    // A font selected on an earlier visit can be gone by the time a long
    // task starts. Catch this before paying for analysis or translation.
    resolve(&prefs, &sample(None)).map_err(|reason| format!("请检查字体设置。{reason}"))?;
    Ok(())
}

fn same_keys(s: &Selection, map: &BTreeMap<String, String>) -> bool {
    s.count == map.len()
        && s.unique
            .iter()
            .all(|&id| map.contains_key(&s.entries[id].source))
}

fn origin(s: &Selection, p: &ParsedPatch, profile: &Profile) -> String {
    if profile.revision == p.revision.id() {
        profile.scan.clone()
    } else if same_keys(s, &p.translations) {
        s.fingerprint.clone()
    } else {
        String::new()
    }
}

fn patch_eligibility(s: &Selection, patch: &ParsedPatch, profile: &Profile) -> (bool, bool) {
    let restorable = !s.fingerprint.is_empty() && origin(s, patch, profile) == s.fingerprint;
    (restorable && same_keys(s, &patch.translations), restorable)
}

fn imported_terms(p: &ParsedPatch, profile: &Profile) -> Result<Vec<Term>, String> {
    if profile.revision == p.revision.id() && !profile.terms.is_empty() {
        serde_json::from_str(&profile.terms).map_err(|_| "已导入的术语记录损坏。".into())
    } else {
        Ok(Vec::new())
    }
}

fn previous_ref(
    s: &Selection,
    patch: Option<&ParsedPatch>,
    profile: &Profile,
) -> Result<Option<Previous>, String> {
    let Some(p) = patch else { return Ok(None) };
    let revision = p.revision.id();
    let scan = origin(s, p, profile);
    let count = p.translations.len();
    let fonts = settings(profile, Some(p));
    let terms = imported_terms(p, profile)?;
    let payload = serde_json::to_vec(&Saved {
        rows: &p.translations,
        lookups: p.lookups.clone(),
        fonts,
        terms,
    })
    .map_err(|_| "备份失败。")?;
    Ok(Some(Previous {
        scan,
        count,
        revision,
        payload,
    }))
}

enum Action<'a> {
    Publish(&'a BTreeMap<String, String>),
    Import(
        &'a BTreeMap<String, String>,
        &'a [Term],
        &'a BTreeSet<String>,
    ),
    Repair,
    Supplement(&'a BTreeMap<String, String>),
    Restore(&'a Saved),
    Restyle(&'a FontSettings),
}

fn replace(
    s: &mut Selection,
    game: &Game,
    store: &mut Store,
    action: Action<'_>,
) -> Result<PathBuf, String> {
    game.preflight(s.revision)?;
    let profile = store.patch_profile()?;
    let old = current(s, game)?;
    let prefs = settings(&profile, old.as_ref());
    let old_terms;
    let requested = match &action {
        Action::Repair => None,
        Action::Import(_, _, lookups) => Some(*lookups),
        Action::Restore(saved) => Some(&saved.lookups),
        _ => old.as_ref().map(|p| &p.lookups),
    };
    let apply = matches!(action, Action::Repair);
    let supplement = matches!(action, Action::Supplement(_));
    let (rows, desired, terms, detach) = match action {
        Action::Publish(data) => (data, &prefs, &[][..], false),
        Action::Import(data, terms, _) => (data, &prefs, terms, true),
        Action::Supplement(data) => {
            let p = old.as_ref().ok_or(NO_GAME)?;
            old_terms = imported_terms(p, &profile)?;
            (data, &prefs, old_terms.as_slice(), false)
        }
        Action::Repair => {
            let p = old.as_ref().ok_or(NO_GAME)?;
            old_terms = imported_terms(p, &profile)?;
            (&p.translations, &prefs, old_terms.as_slice(), false)
        }
        Action::Restore(saved) => (&saved.rows, &saved.fonts, saved.terms.as_slice(), true),
        Action::Restyle(updated) => {
            let p = old.as_ref().ok_or(NO_GAME)?;
            if origin(s, p, &profile) != s.fingerprint {
                return Err("游戏文本已变化，请更新补丁后再更换字体。".into());
            }
            old_terms = imported_terms(p, &profile)?;
            (&p.translations, updated, old_terms.as_slice(), false)
        }
    };
    if s.compatibility
        .excluded
        .iter()
        .any(|key| rows.contains_key(key))
    {
        return Err("补丁与游戏已有的默认语言表冲突，请重新扫描。".into());
    }
    let mut resolved = resolve(desired, &sample(Some(rows)))?;
    // Only the active scan can authorize fallback from a game font.
    // Discard stale backup, imported and UI-supplied font references.
    resolved.fallback.clear();
    if resolved.interface.font != "original" {
        resolved
            .fallback
            .clone_from(&s.compatibility.font_fallbacks);
    }
    let save = Profile {
        scan: s.fingerprint.clone(),
        fonts: serde_json::to_string(desired).map_err(|_| "无法保存字体设置。")?,
        terms: serde_json::to_string(terms).map_err(|_| "无法保存术语。")?,
        ..Default::default()
    };
    let plan = if apply || requested.is_some_and(|r| !r.is_empty()) {
        LookupPlan::for_scan(&s.compatibility.flow, rows, requested)
    } else {
        LookupPlan::default()
    };
    if apply && old.as_ref().is_none_or(|p| plan.count() <= p.lookups.len()) {
        return Err("没有可安全修复的插值，请重新检查。".into());
    }
    let mut prior = previous_ref(s, old.as_ref(), &profile)?;
    if supplement {
        let p = old.as_ref().ok_or(NO_GAME)?;
        let valid: HashSet<_> = s.unique.iter().map(|&i| &s.entries[i].source).collect();
        if rows.keys().any(|k| !valid.contains(k))
            || p.translations.iter().any(|(k, v)| rows.get(k) != Some(v))
            || plan.count() != p.lookups.len()
        {
            return Err(CHANGED.into());
        }
        // The exact old key set was checked as a subset of this scan.
        // Its previous scan ID may predate the new extraction rules.
        prior.as_mut().ok_or(NO_GAME)?.scan = s.fingerprint.clone();
    }
    let (path, revision) = store.patch_change(&save, prior, detach, || {
        let (path, id) = game.install_with_lookups(rows, &resolved, s.revision, &plan)?;
        Ok(((path, id), id.id()))
    })?;
    s.revision = Some(revision);
    s.lookup_revision = None;
    s.display_ticket = None;
    s.visible = None;
    Ok(path)
}

pub(super) fn supplement(
    s: &mut Selection,
    game: &Game,
    store: &mut Store,
    rows: &BTreeMap<String, String>,
) -> Result<(), String> {
    replace(s, game, store, Action::Supplement(rows)).map(|_| ())
}

pub(super) fn repair_lookups(
    s: &mut Selection,
    game: &Game,
    store: &mut Store,
) -> Result<(), String> {
    replace(s, game, store, Action::Repair).map(|_| ())
}

pub(super) fn publish(
    s: &mut Selection,
    game: &Game,
    store: &mut Store,
    rows: &BTreeMap<String, String>,
) -> Result<PathBuf, String> {
    replace(s, game, store, Action::Publish(rows))
}

impl Jobs {
    // Scanning starts background memory/usage reads alongside the import
    // dialog. Queue these queries, but don't queue any filesystem mutation.
    fn patch_reader(&self) -> Result<MutexGuard<'_, Option<Selection>>, String> {
        self.selection.lock().map_err(|_| "请重新打开应用。".into())
    }

    pub fn patch_state(&self, w: &Workspace) -> Result<PatchState, String> {
        let selected = self.patch_reader()?;
        let s = selected.as_ref().ok_or(NO_GAME)?;
        let store = w.open(s, "expert")?;
        let p = current(s, &s.game()?)?;
        let profile = store.patch_profile()?;
        let count = p.as_ref().map_or(0, |p| p.translations.len());
        let (can_export, can_restore) = p
            .as_ref()
            .map(|p| patch_eligibility(s, p, &profile))
            .unwrap_or_default();
        let can_complete = count > 0
            && count < s.count
            && profile.scan == s.fingerprint
            && p.is_some_and(|p| p.revision.id() == profile.revision)
            && store.status()?.is_none();
        Ok(PatchState {
            count,
            backups: store.patch_history(&s.fingerprint)?,
            can_complete,
            can_export,
            can_restore,
        })
    }
    pub fn delete_backup(&self, w: &Workspace, id: &str) -> Result<(), String> {
        let selected = self.exclusive()?;
        let s = selected.as_ref().ok_or(NO_GAME)?;
        w.open(s, "fast")?.delete_backup(id)
    }
    pub fn restore_patch(&self, w: &Workspace, id: &str) -> Result<(), String> {
        let mut selected = self.exclusive()?;
        let s = selected.as_mut().ok_or(NO_GAME)?;
        let (game, _) = s.checked(&|| false)?;
        let mut store = w.open(s, "fast")?;
        let bytes = store.saved_patch(id, &s.fingerprint)?;
        let saved: Saved = serde_json::from_slice(&bytes).map_err(|_| "本地补丁备份已损坏。")?;
        if s.unique
            .iter()
            .filter(|&&i| saved.rows.contains_key(&s.entries[i].source))
            .count()
            != saved.rows.len()
        {
            return Err(CHANGED.into());
        }
        check_terms(&saved.terms)?;
        replace(s, &game, &mut store, Action::Restore(&saved))?;
        Ok(())
    }
    pub fn uninstall_managed(&self, w: &Workspace) -> Result<(), String> {
        let mut selected = self.exclusive()?;
        let s = selected.as_mut().ok_or(NO_GAME)?;
        let game = s.game()?;
        let revision = s.revision.ok_or("没有已安装的汉化补丁。")?;
        let old = current(s, &game)?;
        let mut store = w.open(s, "fast")?;
        let profile = store.patch_profile()?;
        let previous = previous_ref(s, old.as_ref(), &profile)?;
        let saved = Profile {
            fonts: profile.fonts,
            ..Default::default()
        };
        store.patch_change(&saved, previous, true, || {
            game.uninstall_checked(revision)?;
            Ok(((), String::new()))
        })?;
        s.revision = None;
        Ok(())
    }
    pub fn font_state(&self, w: &Workspace) -> Result<FontState, String> {
        let settings = {
            let selected = self.patch_reader()?;
            let s = selected.as_ref().ok_or(NO_GAME)?;
            settings(
                &w.open(s, "fast")?.patch_profile()?,
                current(s, &s.game()?)?.as_ref(),
            )
        };
        let mut fonts = fonts::list_fonts();
        fonts.push(fonts::inspect_font("original")?);
        for style in settings.styles() {
            if style.font != "auto" && !fonts.iter().any(|i| i.font == style.font) {
                if let Ok(item) = fonts::inspect_font(&style.font) {
                    fonts.push(item)
                }
            }
        }
        Ok(FontState { settings, fonts })
    }
    fn font_sample(&self) -> Result<String, String> {
        let selected = self.patch_reader()?;
        let s = selected.as_ref().ok_or(NO_GAME)?;
        let patch = current(s, &s.game()?)?;
        Ok(sample(patch.as_ref().map(|p| &p.translations)))
    }
    pub fn preview_font(&self, font: &str) -> Result<Vec<u8>, String> {
        if font == "auto" {
            fonts::preview_font(&fonts::recommend_font(&self.font_sample()?))
        } else {
            fonts::preview_font(font)
        }
    }
    pub fn check_fonts(&self, settings: &FontSettings) -> Result<Vec<FontCheck>, String> {
        let text = self.font_sample()?;
        fonts::check_fonts(&resolve(settings, &text)?, &text)
    }
    pub fn apply_fonts(&self, w: &Workspace, settings: FontSettings) -> Result<(), String> {
        let mut selected = self.exclusive()?;
        let s = selected.as_mut().ok_or(NO_GAME)?;
        let mut store = w.open(s, "fast")?;
        if s.revision.is_some() {
            let (game, _) = s.checked(&|| false)?;
            replace(s, &game, &mut store, Action::Restyle(&settings))?;
        } else {
            current(s, &s.game()?)?;
            resolve(&settings, &sample(None))?;
            let profile = Profile {
                fonts: serde_json::to_string(&settings).map_err(|_| "字体设置无效。")?,
                ..Default::default()
            };
            store.patch_change(&profile, None, false, || Ok(((), String::new())))?;
        }
        Ok(())
    }
    pub fn export_package(
        &self,
        w: &Workspace,
        path: &Path,
        options: ExportOptions,
    ) -> Result<(), String> {
        let selected = self.exclusive()?;
        let s = selected.as_ref().ok_or(NO_GAME)?;
        let (game, _) = s.checked(&|| false)?;
        let p = current(s, &game)?.ok_or("请先安装完整补丁。")?;
        let profile = w.open(s, "fast")?.patch_profile()?;
        if !patch_eligibility(s, &p, &profile).0 {
            return Err("当前补丁不包含本版完整译文，请完成更新或补译后再导出。".into());
        }
        let game_name = if s.compatibility.title.is_empty() {
            root(&game)?
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        } else {
            s.compatibility.title.clone()
        };
        let metadata = Metadata {
            game_name,
            game_version: s.compatibility.version.clone(),
            author: options.author,
            patch_version: options.patch_version,
        };
        let plan = LookupPlan::for_scan(&s.compatibility.flow, &p.translations, Some(&p.lookups));
        match options.format.as_str() {
            "dlpatch" => {
                let stamps = incremental::stamps(s, &|| false)?;
                package::write_patch_with_lookups(
                    path,
                    &metadata,
                    &source(s, &stamps),
                    &p.translations,
                    &options.terms,
                    &plan,
                )
            }
            "zip" => {
                let mut settings = p.settings;
                settings.fallback.clear();
                if settings.interface.font != "original" {
                    settings
                        .fallback
                        .clone_from(&s.compatibility.font_fallbacks);
                }
                for field in [
                    &mut settings.dialogue,
                    &mut settings.name,
                    &mut settings.choice,
                    &mut settings.interface,
                ] {
                    if field.font != "original" {
                        field.font = "bundled".into()
                    }
                }
                package::write_zip_with_lookups(path, &metadata, &p.translations, &settings, &plan)
            }
            _ => Err("未知补丁格式。".to_owned()),
        }
    }

    pub fn preview_package(&self, path: &Path) -> Result<package::Preview, String> {
        let selected = self.patch_reader()?;
        let s = selected.as_ref().ok_or(NO_GAME)?;
        let stamps = incremental::stamps(s, &|| false)?;
        package::read_patch(path, &source(s, &stamps), &s.compatibility.version).map(|p| p.preview)
    }
    pub fn install_package(
        &self,
        w: &Workspace,
        path: &Path,
        digest: &str,
        partial: bool,
    ) -> Result<(), String> {
        let mut selected = self.exclusive()?;
        let s = selected.as_mut().ok_or(NO_GAME)?;
        let (game, _) = s.checked(&|| false)?;
        let stamps = incremental::stamps(s, &|| false)?;
        let package = package::read_patch(path, &source(s, &stamps), &s.compatibility.version)?;
        if package.preview.digest != digest {
            return Err("所选补丁已更改，请重新预览。".into());
        }
        if package.preview.status == "partial" && !partial {
            return Err("仅部分文本匹配，请明确选择只安装匹配项。".into());
        }
        let mut store = w.open(s, "fast")?;
        replace(
            s,
            &game,
            &mut store,
            Action::Import(&package.translations, &package.terms, &package.lookups),
        )?;
        Ok(())
    }
    pub fn complete_patch(&self, w: &Workspace) -> Result<Task, String> {
        let selected = self.exclusive()?;
        let s = selected.as_ref().ok_or(NO_GAME)?;
        let (game, _) = s.checked(&|| false)?;
        let patch = current(s, &game)?.ok_or("当前没有补丁。")?;
        let mut store = w.open(s, "expert")?;
        if store.status()?.is_some() {
            return Err("已有专家稿，请先处理该稿，避免丢失修改。".into());
        }
        let profile = store.patch_profile()?;
        if patch.revision.id() != profile.revision
            || s.fingerprint != profile.scan
            || patch.translations.len() >= s.count
        {
            return Err("请先为当前游戏安装部分匹配的标准补丁。".into());
        }
        let options = Options {
            mode: "expert".into(),
            terms: imported_terms(&patch, &profile)?,
            ..Default::default()
        };
        config(&options, true)?;
        let plan = Plan::for_editing(&s.entries, &s.scenes, &options, &|| false)?;
        let mut policy = crate::store::StartPolicy {
            stamps: incremental::stamps(s, &|| false)?,
            ..Default::default()
        };
        let seeds = s.unique.iter().enumerate().map(|(id, &i)| {
            let e = &s.entries[i];
            Seed {
                id,
                source: e.source.clone(),
                speaker: e.speaker.clone().unwrap_or_default(),
                scene: s.scenes[i].name.clone(),
                ambiguous: plan.ambiguous(id),
            }
        });
        for (id, &i) in s.unique.iter().enumerate() {
            let e = &s.entries[i];
            if let Some(target) = patch.translations.get(&e.source) {
                policy.inherited.insert(
                    id,
                    crate::store::memory::Inherited {
                        target: target.clone(),
                        // Selecting a first model rebuilds an offline draft.
                        // Preserve this translation until the player unlocks it.
                        locked: true,
                        manual: false,
                        issue: diagnostic(&plan, id, e, target, false),
                    },
                );
            }
        }
        if policy.inherited.len() != patch.translations.len() {
            return Err(CHANGED.into());
        }
        let config = encode_options(&options)?;
        store.start_with_memory(
            &s.fingerprint,
            &w.signature(&config),
            &config,
            seeds,
            policy,
            plan.memory_notes(),
        )?;
        w.state(s, &store)
    }
}
fn source<'a>(s: &'a Selection, stamps: &'a [String]) -> Source<'a> {
    Source {
        fingerprint: &s.fingerprint,
        entries: &s.entries,
        unique: &s.unique,
        stamps,
    }
}
