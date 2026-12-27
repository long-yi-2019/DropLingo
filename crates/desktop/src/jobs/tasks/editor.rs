use super::run::{mark_published, Runner};
use super::*;
use crate::store::Page;

fn automatic_mode(mode: &str) -> Result<(), String> {
    if matches!(mode, "fast" | "quality") {
        Ok(())
    } else {
        Err("请在专家工作区处理该条目。".into())
    }
}

impl Jobs {
    pub fn refused_rows(&self, w: &Workspace, mode: &str, offset: usize) -> Result<Page, String> {
        automatic_mode(mode)?;
        let selected = self.selection.lock().map_err(|_| NO_GAME)?;
        let s = selected.as_ref().ok_or(NO_GAME)?;
        w.matching(s, mode)?.page("", "refused", "", offset, 20)
    }
    pub fn save_refused(
        &self,
        w: &Workspace,
        mode: &str,
        id: usize,
        target: String,
    ) -> Result<Task, String> {
        automatic_mode(mode)?;
        // An explicit offline decision must survive a resumed polish pass.
        self.save_line(w, mode, id, target, true)
    }

    /// Explicit one-line retranslation. Reuse the original route, never
    /// publish on success, and never discard a usable draft on failure.
    pub fn retry_repair(
        &self,
        w: &Workspace,
        model: &dyn Brain,
        mode: &str,
        id: usize,
    ) -> Result<Task, String> {
        automatic_mode(mode)?;
        let selected = self.exclusive()?;
        let s = selected.as_ref().ok_or(NO_GAME)?;
        self.cancellable(CANCELLED, |stop| {
            let mut store = w.matching(s, mode)?;
            let state = w.state(s, &store)?;
            if !state.compatible {
                return Err(INCOMPATIBLE.into());
            }
            if !store.refused_at(id)? {
                return Err("该条目不在异常列表，请刷新。".into());
            }
            let game = s.before_request(stop)?;
            patches::before_request(s, w, &game)?;
            let opt = &state.options;
            let plan = Plan::new_cancellable(&s.entries, &s.scenes, opt, stop)?;
            let mut translated = store.translated()?;
            translated.remove(&id);
            let mut context = plan.context(&s.entries, &[id], opt, &translated);
            context["protectControls"] = Value::Bool(true);
            let (metered, _) = w.metered_run(s, model, opt, None)?;
            let client = metered.as_ref().map_or(model, |m| m as &dyn Brain);
            let row = &s.entries[s.unique[id]];
            let response = client.lines(std::slice::from_ref(row), &context, None, stop)?;
            if stop() {
                return Err(CANCELLED.into());
            }
            if let [Some(t)] = response.as_slice() {
                if validate(&row.source, t).is_ok() {
                    let issue = with_names(&plan, id, row, t, false, &translated);
                    store.save(&[Update {
                        id,
                        target: t.clone(),
                        issue,
                        locked: true,
                    }])?;
                }
            }
            w.state(s, &store)
        })
    }

    pub fn publish_repairs(&self, w: &Workspace, mode: &str) -> Result<Translation, String> {
        automatic_mode(mode)?;
        self.publish_draft(w, mode)
    }

    pub fn prepare_expert(
        &self,
        w: &Workspace,
        options: Options,
        intent: Intent,
    ) -> Result<Task, String> {
        config(&options, true)?;
        let selected = self.exclusive()?;
        let s = selected.as_ref().filter(|s| s.count > 0).ok_or(NO_GAME)?;
        if intent == Intent::Resume {
            // Model credentials are deliberately not required for offline editing.
            return w.state(s, &w.expert(s)?);
        }
        self.cancellable(CANCELLED, |stop| {
            s.checked(stop)?;
            // An old draft may exceed the new model budget. Local creation
            // and editing stay available, while actual model calls plan anew.
            let plan = Plan::for_editing(&s.entries, &s.scenes, &options, stop)?;
            w.state(s, &w.prepare(s, &options, intent, &plan, stop)?)
        })
    }

    pub fn save_options(&self, w: &Workspace, options: Options) -> Result<Task, String> {
        config(&options, true)?;
        let selected = self.exclusive()?;
        let s = selected.as_ref().ok_or(NO_GAME)?;
        let mut store = w.expert(s)?;
        let current = w.state(s, &store)?;
        if !current.compatible {
            return Err(INCOMPATIBLE.into());
        }
        if current.options == options {
            return Ok(current);
        }
        let config = encode_options(&options)?;
        let plan = Plan::new(&s.entries, &s.scenes, &options)?;
        if current.done > 0
            && (current.options.terms != options.terms
                || current.options.semantic_review != options.semantic_review
                || current.options.memory_notes != options.memory_notes)
        {
            let fixed: HashSet<_> = options.terms.iter().map(|t| t.source.as_str()).collect();
            let translated = store.translated()?;
            let mut changed = Vec::new();
            for (id, target, old) in store.translated_issues()? {
                let idx = *plan.unique.get(id).ok_or(CHANGED)?;
                let source = s.entries[idx].source.as_str();
                let new = preserve_warning(
                    with_names(
                        &plan,
                        id,
                        &s.entries[idx],
                        &target,
                        fixed.contains(source),
                        &translated,
                    ),
                    &old,
                );
                if new != old {
                    changed.push((id, new));
                }
            }
            let refs = changed
                .iter()
                .map(|(id, s)| (*id, s.as_str()))
                .collect::<Vec<_>>();
            store.configure(&w.signature(&config), &config, &refs, plan.memory_notes())?;
        } else {
            store.configure(&w.signature(&config), &config, &[], plan.memory_notes())?;
        }
        w.state(s, &store)
    }

    // The webview can fetch the page, the scene list and row context at
    // the same time. Serialize these short reads on the blocking thread.
    fn read_expert<T>(
        &self,
        w: &Workspace,
        read: impl FnOnce(&Selection, &Store) -> Result<T, String>,
    ) -> Result<T, String> {
        let selected = self.selection.lock().map_err(|_| "请重新打开应用。")?;
        let s = selected.as_ref().ok_or(NO_GAME)?;
        read(s, &w.expert(s)?)
    }

    pub fn rows(
        &self,
        w: &Workspace,
        query: &str,
        filter: &str,
        scene: &str,
        offset: usize,
        limit: usize,
    ) -> Result<Page, String> {
        self.read_expert(w, |_, db| db.page(query, filter, scene, offset, limit))
    }
    pub fn memories(
        &self,
        w: &Workspace,
        offset: usize,
        limit: usize,
    ) -> Result<crate::store::NotePage, String> {
        self.read_expert(w, |_, db| db.memories(offset, limit))
    }
    pub fn scenes(&self, w: &Workspace) -> Result<Vec<String>, String> {
        self.read_expert(w, |_, db| db.scenes())
    }
    pub fn context(&self, w: &Workspace, id: usize) -> Result<Vec<String>, String> {
        self.read_expert(w, |s, _| {
            let pos = *s.unique.get(id).ok_or("条目不存在。")?;
            let mut indices = Vec::new();
            let mut current = s.scenes[pos].previous;
            while let Some(prev) = current {
                indices.push(prev);
                if indices.len() == 3 {
                    break;
                }
                current = s.scenes[prev].previous;
            }
            indices.reverse();
            indices.push(pos);
            for next in pos + 1..(pos + 4).min(s.scenes.len()) {
                if s.scenes[next].branch != s.scenes[pos].branch
                    || s.scenes[next].previous != Some(next - 1)
                {
                    break;
                }
                indices.push(next);
            }
            let mut lines: Vec<_> = indices
                .into_iter()
                .map(|i| {
                    let prefix = if i == pos { "▶ " } else { "" };
                    let who = s.entries[i]
                        .speaker
                        .as_ref()
                        .map(|v| format!("{v} · "))
                        .unwrap_or_default();
                    format!("{prefix}{who}{}", s.entries[i].source)
                })
                .collect();
            for (i, e) in s
                .entries
                .iter()
                .enumerate()
                .skip(pos + 1)
                .filter(|(_, e)| e.source == s.entries[pos].source)
                .take(3)
            {
                lines.push(format!(
                    "另见 {} · {} · 第 {} 行",
                    s.scenes[i].name, e.file, e.line
                ));
            }
            Ok(lines)
        })
    }

    pub fn edit_row(
        &self,
        w: &Workspace,
        id: usize,
        target: String,
        locked: bool,
    ) -> Result<Task, String> {
        self.save_line(w, "expert", id, target, locked)
    }

    fn save_line(
        &self,
        w: &Workspace,
        mode: &str,
        id: usize,
        target: String,
        locked: bool,
    ) -> Result<Task, String> {
        let selected = self.exclusive()?;
        let s = selected.as_ref().ok_or(NO_GAME)?;
        let idx = *s.unique.get(id).ok_or("条目不存在。")?;
        let entry = &s.entries[idx];
        validate(&entry.source, &target)?;
        let mut store = w.matching(s, mode)?;
        if mode != "expert" && !store.refused_at(id)? {
            return Err("该条目不是待处理的拒译，请刷新后重试。".into());
        }
        let original = w.state(s, &store)?;
        // A single edit should not re-index the entire novel.
        let mut local = original.options;
        local.memory_notes.clear();
        local.memory = false;
        let plan = Plan::for_editing(
            std::slice::from_ref(entry),
            std::slice::from_ref(&s.scenes[idx]),
            &local,
            &|| false,
        )?;
        let fixed = local.terms.iter().any(|term| entry.source == term.source);
        let issue = diagnostic(&plan, 0, entry, &target, fixed);
        store.save(&[Update {
            id,
            target,
            locked,
            issue,
        }])?;
        w.state(s, &store)
    }

    pub fn retranslate(
        &self,
        w: &Workspace,
        model: &dyn Brain,
        ids: &[usize],
        options: Options,
    ) -> Result<Task, String> {
        config(&options, true)?;
        let selected = self.exclusive()?;
        let s = selected.as_ref().ok_or(NO_GAME)?;
        if ids.is_empty() || ids.len() > 64 || ids.iter().any(|&id| id >= s.count) {
            return Err("请选择 1 到 64 条有效的原文。".into());
        }
        self.cancellable(CANCELLED, |stop| {
            let mut store = w.expert(s)?;
            let saved = w.state(s, &store)?;
            if !saved.compatible || saved.options != options {
                return Err(INCOMPATIBLE.into());
            }
            let locked = store.locked()?;
            let wanted: HashSet<_> = ids
                .iter()
                .copied()
                .filter(|id| !locked.contains(id))
                .collect();
            if wanted.is_empty() {
                return Err("所选条目已锁定，请先解锁。".into());
            }
            let game = s.before_request(stop)?;
            patches::before_request(s, w, &game)?;
            let mut plan = Plan::new_cancellable(&s.entries, &s.scenes, &options, stop)?;
            if options.references {
                plan.set_references(store.references()?);
            }
            let (metered, _) = w.metered_run(s, model, &options, None)?;
            let model = metered.as_ref().map_or(model, |m| m as &dyn Brain);
            let runner = Runner {
                live: &self.live,
                replay: w.replay(&store, &options, s, false)?,
                selection: s,
                rules: RuleSet::new(&options.rules, &options.terms)?,
                fixed: options
                    .terms
                    .iter()
                    .map(|t| (t.source.clone(), t.target.clone()))
                    .collect(),
                drafts: HashMap::new(),
                attempts: HashMap::new(),
                plan: &plan,
                options: &options,
                model,
                stop,
            };
            let mut translated = store.translated()?;
            let previous: HashMap<_, _> = wanted
                .iter()
                .filter_map(|&id| translated.remove(&id).map(|text| (id, text)))
                .collect();
            let mut changes = run::Work::new();
            for b in &plan.batches {
                let ids: Vec<_> = b
                    .ids
                    .iter()
                    .copied()
                    .filter(|id| wanted.contains(id))
                    .collect();
                if !ids.is_empty() {
                    let mut updates = runner.batch(&ids, &translated, |_| Ok(()))?;
                    for u in &mut updates.rows {
                        if u.issue == crate::store::recovery::QUEUED {
                            u.issue = crate::store::recovery::FAILED.into();
                        }
                        if u.issue == crate::store::REFUSED_INITIAL
                            || u.issue == crate::store::recovery::FAILED
                        {
                            if let Some(old) = previous.get(&u.id).filter(|old| *old != &u.target) {
                                u.target.clone_from(old);
                                u.issue = if u.issue == crate::store::REFUSED_INITIAL {
                                    crate::store::REFUSED_RETRY
                                } else {
                                    crate::store::INVALID_RETRY
                                }
                                .into();
                            }
                        }
                        translated.insert(u.id, u.target.clone());
                    }
                    changes.answers.extend(updates.answers);
                    changes.rows.extend(updates.rows);
                    changes.originals.extend(updates.originals);
                }
            }
            if stop() {
                return Err(CANCELLED.into());
            }
            changes.commit(&mut store)?;
            w.state(s, &store)
        })
    }

    pub fn publish(&self, w: &Workspace) -> Result<Translation, String> {
        self.publish_draft(w, "expert")
    }

    fn publish_draft(&self, w: &Workspace, mode: &str) -> Result<Translation, String> {
        let mut selected = self.exclusive()?;
        let s = selected.as_mut().ok_or(NO_GAME)?;
        self.cancellable(CANCELLED, |stop| {
            let mut store = w.matching(s, mode)?;
            let state = w.state(s, &store)?;
            if mode != "expert"
                && (state.installed || state.stage != "complete" || state.done != state.total)
            {
                return Err("请先完成翻译并保存修改，再重新生成补丁。".into());
            }
            if state.options.polish && state.stage != "complete" && state.prompt_matches {
                return Err("全文精校尚未完成，请继续任务或关闭精校后再发布。".into());
            }
            let flagged = state.flagged;
            let translated = store.translated()?;
            let mut result = self.publish_rows(s, &mut store, translated, stop, || {})?;
            review_notice(flagged, state.refused, &mut result.warnings);
            mark_published(&mut store, &mut result.warnings);
            Ok(result)
        })
    }
}
