use super::*;
mod repair;
mod watch;
use crate::store::{REFUSED_INITIAL, REFUSED_POLISH, REFUSED_REVIEW};

pub(super) struct Runner<'a> {
    pub live: &'a live::Stream,
    pub replay: crate::store::reuse::Replay,
    pub rules: RuleSet,
    pub fixed: HashMap<String, String>,
    pub drafts: HashMap<usize, String>,
    pub attempts: HashMap<usize, usize>,
    pub selection: &'a Selection,
    pub plan: &'a Plan,
    pub options: &'a Options,
    pub model: &'a dyn Brain,
    pub stop: &'a (dyn Fn() -> bool + Sync),
}

#[derive(Default)]
pub(super) struct ReviewCheckpoint {
    repairing: bool,
    attempts: Vec<(usize, usize)>,
    drafts: Vec<(usize, String)>,
    declined: Vec<Update>,
}

impl ReviewCheckpoint {
    fn save(self, store: &mut Store) -> Result<(), String> {
        if self.repairing {
            store.checkpoint_repair(&self.drafts, &self.declined, &self.attempts)
        } else {
            store.checkpoint_draft(&self.drafts, &self.declined)
        }
    }
}

pub(super) struct Work {
    pub answers: Vec<crate::store::reuse::Answer>,
    pub rows: Vec<Update>,
    pub originals: Vec<(usize, String)>,
}

impl Work {
    pub fn new() -> Self {
        Self {
            answers: Vec::new(),
            rows: Vec::new(),
            originals: Vec::new(),
        }
    }
    pub fn commit(&self, store: &mut Store) -> Result<(), String> {
        self.commit_at(store, None)
    }

    fn commit_at(
        &self,
        store: &mut Store,
        stage: Option<(&str, usize, usize)>,
    ) -> Result<(), String> {
        store.commit_batch(&self.rows, &self.originals, stage, &self.answers)
    }
}

impl Runner<'_> {
    fn check(&self) -> Result<(), String> {
        if (self.stop)() {
            Err(CANCELLED.into())
        } else {
            Ok(())
        }
    }

    fn entry(&self, id: usize) -> &Entry {
        &self.selection.entries[self.plan.unique[id]]
    }

    fn issues(&self, id: usize, target: &str, translated: &HashMap<usize, String>) -> String {
        let entry = self.entry(id);
        let fixed = self.fixed.contains_key(&entry.source);
        with_names(self.plan, id, entry, target, fixed, translated)
    }

    fn focus(&self, id: usize, issue: &str) -> Option<String> {
        let entry = self.entry(id);
        if self.fixed.contains_key(&entry.source) {
            return None;
        }
        if !issue.is_empty() {
            return Some(issue.into());
        }
        if self.plan.ambiguous(id) {
            return Some("同一原文出现在多处语境".into());
        }
        if entry.kind == Kind::Character {
            return Some("核对人物译名".into());
        }
        if entry.kind == Kind::Choice {
            return Some("核对选项意图和条件".into());
        }
        if entry.source.contains(['[', '{']) {
            return Some("核对变量指代或标签内语义".into());
        }
        (entry.source.chars().count() > 140).then(|| "长句可能遗漏信息".into())
    }

    pub(super) fn batch(
        &self,
        ids: &[usize],
        translated: &HashMap<usize, String>,
        mut reviewing: impl FnMut(ReviewCheckpoint) -> Result<(), String>,
    ) -> Result<Work, String> {
        self.check()?;
        let items: Vec<_> = ids.iter().map(|&id| self.entry(id).clone()).collect();
        // Build the wire subset before charging for a request. Exact glossary
        // entries and cached, validated drafts are already resolved locally.
        let mut raw = vec![String::new(); ids.len()];
        let mut declined = vec![false; ids.len()];
        let mut invalid = vec![false; ids.len()];
        let mut pending = Vec::new();
        let mut normalized = Vec::new();
        let mut slots = Vec::new();
        for (i, (&id, entry)) in ids.iter().zip(&items).enumerate() {
            if let Some(t) = self
                .fixed
                .get(&entry.source)
                .or_else(|| self.drafts.get(&id))
            {
                raw[i] = t.clone();
            } else {
                let mut e = entry.clone();
                e.source = self.rules.pre(entry)?;
                normalized.push(e);
                slots.push(i);
                pending.push(id);
            }
        }
        let mut work = Work::new();
        if !pending.is_empty() {
            let mut context =
                self.plan
                    .context(&self.selection.entries, &pending, self.options, translated);
            context["protectControls"] = Value::Bool(!self.options.study_plain_first_pass);
            let output = self.replay.request(
                &mut work.answers,
                pending[0],
                &normalized,
                &context,
                None,
                || self.request(&pending, &normalized, translated, &mut reviewing),
            )?;
            for (i, text) in slots.into_iter().zip(output) {
                match text {
                    Some(s) if s.is_empty() => {
                        invalid[i] = true;
                        raw[i] = items[i].source.clone();
                    }
                    Some(s) => raw[i] = s,
                    None => {
                        declined[i] = true;
                        raw[i] = items[i].source.clone();
                    }
                }
            }
        }
        self.check()?;
        let mut focus = Vec::new();
        for (i, (&id, e)) in ids.iter().zip(&items).enumerate() {
            validate(&e.source, &raw[i])?;
            if declined[i] || invalid[i] {
                work.rows.push(Update {
                    id,
                    target: e.source.clone(),
                    locked: false,
                    issue: if invalid[i] {
                        self.failed_issue()
                    } else {
                        REFUSED_INITIAL
                    }
                    .into(),
                });
                continue;
            }
            let target = if let Some(chosen) = self.fixed.get(&e.source) {
                chosen.clone()
            } else {
                self.rules.post(e, &raw[i])?
            };
            validate(&e.source, &target)?;
            let issue = self.issues(id, &target, translated);
            if self.options.review {
                if let Some(reason) = self.focus(id, &issue) {
                    focus.push((i, reason));
                }
            }
            work.rows.push(Update {
                id,
                target,
                locked: false,
                issue,
            });
        }
        if !focus.is_empty() {
            let mut checkpoint = ReviewCheckpoint {
                drafts: Vec::new(),
                declined: Vec::new(),
                ..Default::default()
            };
            for (i, row) in work.rows.iter().enumerate() {
                if declined[i] || invalid[i] {
                    checkpoint.declined.push(row.clone());
                } else {
                    checkpoint.drafts.push((row.id, raw[i].clone()));
                }
            }
            reviewing(checkpoint)?;
            self.check()?;
            let subset: Vec<_> = focus.iter().map(|(i, _)| items[*i].clone()).collect();
            let draft: Vec<_> = focus
                .iter()
                .map(|(i, _)| work.rows[*i].target.clone())
                .collect();
            let review_ids: Vec<_> = focus.iter().map(|(i, _)| ids[*i]).collect();
            let mut context = self.plan.context(
                &self.selection.entries,
                &review_ids,
                self.options,
                translated,
            );
            context["protectControls"] = Value::Bool(!self.options.study_plain_first_pass);
            context["issues"] = Value::Array(
                focus
                    .iter()
                    .enumerate()
                    .map(|(id, (_, reason))| serde_json::json!({"id":id,"reason":reason}))
                    .collect(),
            );
            let corrected = self.replay.request(
                &mut work.answers,
                review_ids[0],
                &subset,
                &context,
                Some(&draft),
                || self.model.lines(&subset, &context, Some(&draft), self.stop),
            )?;
            self.check()?;
            if corrected.len() != subset.len() {
                return Err("模型返回的校对条数不符。".into());
            }
            for ((i, _), new) in focus.into_iter().zip(corrected) {
                match new {
                    Some(ref text) if validate(&items[i].source, text).is_err() => continue,
                    Some(text) => self.apply_revision(&mut work.rows[i], text, translated)?,
                    None => work.rows[i].issue = REFUSED_REVIEW.into(),
                }
            }
        }
        for (r, original) in work.rows.iter().zip(raw) {
            if r.target != original {
                work.originals.push((r.id, original));
            }
        }
        Ok(work)
    }

    fn apply_revision(
        &self,
        row: &mut Update,
        new: String,
        translated: &HashMap<usize, String>,
    ) -> Result<(), String> {
        if new == row.target {
            return Ok(());
        }
        let target = self.rules.revision(self.entry(row.id), &new)?;
        let issue = self.issues(row.id, &target, translated);
        // Never trade a good name or a clean draft for a detectable regression.
        if (issue.is_empty() || !row.issue.is_empty())
            && (!self.plan.conflict(row.id, &target) || self.plan.conflict(row.id, &row.target))
            && (!self.plan.inconsistent_name(row.id, &target, translated)
                || self.plan.inconsistent_name(row.id, &row.target, translated))
        {
            row.target = target;
            row.issue = issue;
        }
        Ok(())
    }

    fn execute(
        &self,
        store: &mut Store,
        sample: Option<usize>,
        progress: &mut impl FnMut(TaskProgress),
    ) -> Result<HashMap<usize, String>, String> {
        let mut translated = store.translated()?;
        let total = self.plan.unique.len();
        if sample.is_some() && translated.len() == total {
            // The workspace may already contain every line via local reuse.
            store.save_auto(&[], &[], Some(("consistency", 0, total)))?;
        }
        progress(TaskProgress::new(translated.len(), total, "translating"));
        let mut pending = schedule::Schedule::new(
            self.selection,
            self.plan,
            self.options,
            &translated,
            self.stop,
        )?;
        let mut chooser = sample
            .map(|limit| {
                sampling::Chooser::new(
                    self.selection,
                    self.plan,
                    pending.batches(),
                    self.options.review,
                    limit,
                    self.stop,
                )
            })
            .transpose()?;
        loop {
            self.check()?;
            let wave = match &mut chooser {
                Some(sampler) => pending.take_sample(sampler),
                None => pending.take(),
            };
            if wave.is_empty() {
                break;
            }
            let before = self.model.usage().throttled;
            let cache = || self.model.http().and_then(OpenAiTranslator::cache_sample);
            let previous = cache();
            let started = std::time::Instant::now();
            let completed = if wave.len() == 1 {
                let work = self.batch(&wave[0], &translated, |raw| {
                    let repair = raw.repairing;
                    raw.save(store)?;
                    self.progress(
                        store,
                        progress,
                        if repair { "repairing" } else { "review" },
                        translated.len(),
                        if repair {
                            None
                        } else {
                            wave[0].first().copied()
                        },
                    )
                })?;
                self.check()?;
                // A pause can be requested from the very next progress event.
                // Save a completed trial's pending check with its final rows.
                let stage = (sample.is_some() && translated.len() + work.rows.len() == total)
                    .then_some(("consistency", 0, total));
                work.commit_at(store, stage)?;
                self.record(&work.rows);
                self.progress(
                    store,
                    progress,
                    "translating",
                    translated.len() + work.rows.len(),
                    wave[0].first().copied(),
                )?;
                work.rows
            } else {
                self.parallel(&wave, &translated, store, progress)?
            };
            pending.complete(
                self.model.usage().throttled > before,
                started.elapsed(),
                schedule::difference(previous, cache()),
            );
            translated.extend(completed.into_iter().map(|u| (u.id, u.target)));
        }
        self.check()?;
        if sample.is_some() {
            // Even when the entire game fit the trial, full consistency,
            // optional polish and installation require an explicit resume.
            return Ok(translated);
        }
        if translated.len() != total {
            return Err("任务仍有未翻译条目。".into());
        }
        self.drain_repairs(store, &mut translated, progress)?;
        self.finish(store, translated, progress)
    }

    // Once translations exist, compare each mention against the full cast,
    // even where the declaration came later than the first use. A checkpoint
    // and the modifications it describes always share one SQLite transaction.
    fn finish(
        &self,
        store: &mut Store,
        mut translated: HashMap<usize, String>,
        progress: &mut impl FnMut(TaskProgress),
    ) -> Result<HashMap<usize, String>, String> {
        let state = store.status()?.ok_or(NO_TASK)?;
        if state.stage == "complete" {
            return Ok(translated);
        }
        let total = translated.len();
        let locked = store.locked()?;
        let mut cursor = if state.stage == "polish" {
            state.stage_done
        } else {
            0
        };
        if state.stage != "polish" {
            let start = if state.stage == "consistency" {
                state.stage_done
            } else {
                0
            };
            self.progress(store, progress, "consistency", start, None)?;
            let mut page = start;
            while page < total {
                self.check()?;
                let end = (page + 1024).min(total);
                let mut changed = Vec::new();
                for (id, target, old) in store.range(page, end)? {
                    let issue = preserve_warning(self.issues(id, &target, &translated), &old);
                    if issue != old {
                        changed.push(Update {
                            id,
                            target,
                            issue,
                            locked: locked.contains(&id),
                        });
                    }
                }
                store.save_auto(&changed, &[], Some(("consistency", end, total)))?;
                self.progress(store, progress, "consistency", end, None)?;
                page = end;
            }
        }
        self.check()?;
        if self.options.polish {
            let refused = store.refused_ids()?;
            let inherited = store.inherited_ids()?;
            self.progress(store, progress, "polish", cursor, None)?;
            for b in &self.plan.batches {
                let end = b.ids.last().ok_or(NO_TASK)? + 1;
                if end <= cursor {
                    continue;
                }
                self.check()?;
                let ids: Vec<_> = b
                    .ids
                    .iter()
                    .copied()
                    .filter(|id| {
                        *id >= cursor
                            && !locked.contains(id)
                            && !refused.contains(id)
                            && !inherited.contains(id)
                            && !self.fixed.contains_key(&self.entry(*id).source)
                            && self.entry(*id).kind != Kind::Character
                    })
                    .collect();
                let mut work = Work::new();
                if !ids.is_empty() {
                    let items: Vec<_> = ids.iter().map(|&id| self.entry(id).clone()).collect();
                    let drafts: Vec<_> = ids.iter().map(|id| translated[id].clone()).collect();
                    let mut ctx =
                        self.plan
                            .context(&self.selection.entries, &ids, self.options, &translated);
                    ctx["polish"] = Value::Bool(true);
                    ctx["protectControls"] = Value::Bool(!self.options.study_plain_first_pass);
                    let revisions = self.replay.request(
                        &mut work.answers,
                        ids[0],
                        &items,
                        &ctx,
                        Some(&drafts),
                        || self.model.lines(&items, &ctx, Some(&drafts), self.stop),
                    )?;
                    self.check()?;
                    if revisions.len() != items.len() {
                        return Err("模型返回的精校条数不符。".into());
                    }
                    for ((id, draft), new) in ids.into_iter().zip(drafts).zip(revisions) {
                        let mut row = Update {
                            id,
                            target: draft.clone(),
                            issue: self.issues(id, &draft, &translated),
                            locked: false,
                        };
                        let Some(new) = new else {
                            row.issue = REFUSED_POLISH.into();
                            work.rows.push(row);
                            continue;
                        };
                        if validate(&self.entry(id).source, &new).is_err() {
                            continue;
                        }
                        self.apply_revision(&mut row, new, &translated)?;
                        if row.target != draft {
                            work.originals.push((id, draft));
                            work.rows.push(row);
                        }
                    }
                }
                self.check()?;
                store.commit_batch(
                    &work.rows,
                    &work.originals,
                    Some(("polish", end, total)),
                    &work.answers,
                )?;
                self.record(&work.rows);
                translated.extend(work.rows.into_iter().map(|u| (u.id, u.target)));
                cursor = end;
                self.progress(store, progress, "polish", cursor, None)?;
            }
        }
        self.check()?;
        store.save_auto(&[], &[], Some(("complete", total, total)))?;
        Ok(translated)
    }

    fn record(&self, rows: &[Update]) {
        self.live.record(rows, |id| self.entry(id));
    }

    fn progress(
        &self,
        store: &Store,
        progress: &mut impl FnMut(TaskProgress),
        stage: &'static str,
        position: usize,
        batch_id: Option<usize>,
    ) -> Result<(), String> {
        let (done, flagged, corrected) = store.counters()?;
        let mut p = TaskProgress::new(done, self.plan.unique.len(), stage);
        p.recovery = store.recovery()?;
        p.reused = store.reused()?;
        p.flagged = flagged;
        p.corrected = corrected;
        p.pipeline_done = position;
        if stage == "repairing" && done == p.total {
            p.pipeline_total = position + p.recovery.queued;
        }
        p.batch_id = batch_id;
        progress(p);
        Ok(())
    }

    /// Workers share an immutable snapshot. Only the coordinator owns SQLite
    /// and reports progress, in completion order, after each transaction.
    fn parallel(
        &self,
        wave: &[Vec<usize>],
        translated: &HashMap<usize, String>,
        store: &mut Store,
        progress: &mut impl FnMut(TaskProgress),
    ) -> Result<Vec<Update>, String> {
        enum Event {
            Reviewing(ReviewCheckpoint, std::sync::mpsc::Sender<()>),
            Finished(Result<Work, String>),
        }
        std::thread::scope(|scope| {
            let (sender, events) = std::sync::mpsc::channel();
            let mut workers = Vec::new();
            for ids in wave {
                let sender = sender.clone();
                workers.push(scope.spawn(move || {
                    let result = self.batch(ids, translated, |drafts| {
                        let (ack, proceed) = std::sync::mpsc::channel();
                        sender
                            .send(Event::Reviewing(drafts, ack))
                            .map_err(|_| CANCELLED)?;
                        proceed.recv().map_err(|_| CANCELLED.to_string())
                    });
                    let _ = sender.send(Event::Finished(result));
                }));
            }
            drop(sender);

            let mut completed = Vec::new();
            let mut failure = None;
            let received = events.into_iter().try_for_each(|event| {
                self.check()?;
                let (stage, batch_id) = match event {
                    Event::Reviewing(raw, ack) => {
                        let repair = raw.repairing;
                        let id = raw.drafts.first().map(|i| i.0);
                        raw.save(store)?;
                        ack.send(()).map_err(|_| CANCELLED)?;
                        if repair {
                            ("repairing", None)
                        } else {
                            ("review", id)
                        }
                    }
                    Event::Finished(Ok(batch)) => {
                        batch.commit(store)?;
                        self.record(&batch.rows);
                        let id = batch.rows.first().map(|r| r.id);
                        completed.extend(batch.rows);
                        ("translating", id)
                    }
                    Event::Finished(Err(error)) => {
                        // A failed sibling must not lose independent valid work.
                        failure.get_or_insert(error);
                        return Ok::<(), String>(());
                    }
                };
                self.progress(
                    store,
                    progress,
                    stage,
                    translated.len() + completed.len(),
                    batch_id,
                )
            });
            // Always join in-flight requests before releasing the selection lock.
            for worker in workers {
                if worker.join().is_err() {
                    failure.get_or_insert_with(|| "并行翻译线程中断。".into());
                }
            }
            received?;
            failure.map_or(Ok(completed), Err)
        })
    }
}

enum RunKind {
    Translate { resume: bool },
    Trial(Calibration),
}

impl Jobs {
    pub fn run_task(
        &self,
        w: &Workspace,
        model: &dyn Brain,
        options: Options,
        resume: bool,
        progress: impl FnMut(TaskProgress),
    ) -> Result<Task, String> {
        self.run_with_preview(w, model, options, resume, false, progress)
    }

    pub fn run_with_preview(
        &self,
        w: &Workspace,
        model: &dyn Brain,
        options: Options,
        resume: bool,
        preview: bool,
        progress: impl FnMut(TaskProgress),
    ) -> Result<Task, String> {
        self.execute_task(
            w,
            model,
            options,
            RunKind::Translate { resume },
            preview,
            progress,
        )
    }

    pub fn calibrate(
        &self,
        w: &Workspace,
        model: &dyn Brain,
        options: Options,
        limits: Calibration,
        progress: impl FnMut(TaskProgress),
    ) -> Result<Task, String> {
        self.calibrate_with_preview(w, model, options, limits, false, progress)
    }

    pub fn calibrate_with_preview(
        &self,
        w: &Workspace,
        model: &dyn Brain,
        options: Options,
        limits: Calibration,
        preview: bool,
        progress: impl FnMut(TaskProgress),
    ) -> Result<Task, String> {
        limits.validate()?;
        self.execute_task(w, model, options, RunKind::Trial(limits), preview, progress)
    }

    fn execute_task(
        &self,
        w: &Workspace,
        model: &dyn Brain,
        options: Options,
        kind: RunKind,
        preview: bool,
        mut progress: impl FnMut(TaskProgress),
    ) -> Result<Task, String> {
        let (resume, limits) = match kind {
            RunKind::Translate { resume } => (resume, None),
            RunKind::Trial(limits) => (false, Some(limits)),
        };
        config(&options, false)?;
        let mut selected = self.exclusive()?;
        let selection = selected.as_mut().filter(|s| s.count > 0).ok_or(NO_GAME)?;
        let _session = self.live.start(preview);
        self.cancellable(CANCELLED, |stop| {
            progress(TaskProgress::new(0, selection.count, "checking"));
            let game = selection.before_request(stop)?;
            patches::before_request(selection, w, &game)?;
            let mut plan =
                Plan::new_cancellable(&selection.entries, &selection.scenes, &options, stop)?;
            if stop() {
                return Err(CANCELLED.into());
            }
            let intent = if limits.is_some() {
                sampling::intent(w, selection, &options)?
            } else if resume {
                Intent::Resume
            } else if options.mode == "expert" {
                Intent::Refresh
            } else {
                Intent::Replace
            };
            let (metered, tracker) = w.metered_run(selection, model, &options, limits)?;
            let model = metered.as_ref().map_or(model, |m| m as &dyn Brain);
            let mut store = w.prepare(selection, &options, intent, &plan, stop)?;
            if options.references && options.mode == "expert" {
                plan.set_references(store.references()?);
            }
            let runner = Runner {
                live: &self.live,
                replay: w.replay(
                    &store,
                    &options,
                    selection,
                    resume || options.mode != "expert",
                )?,
                selection,
                rules: RuleSet::new(&options.rules, &options.terms)?,
                fixed: options
                    .terms
                    .iter()
                    .map(|t| (t.source.clone(), t.target.clone()))
                    .collect(),
                drafts: store.drafts()?,
                attempts: store.attempts()?,
                plan: &plan,
                options: &options,
                model,
                stop,
            };
            let mut forecasting = w.forecasting(selection, &plan, &options, &store, tracker)?;
            let mut reused = store.reused()?;
            let mut recovery = store.recovery()?;
            let mut report = |mut p: TaskProgress| {
                if p.stage == "cooldown" {
                    let wait = p.recovery.wait_seconds;
                    p.recovery = recovery;
                    p.recovery.wait_seconds = wait;
                } else if p.batch_id.is_some()
                    || matches!(p.stage, "repairing" | "consistency" | "polish")
                {
                    recovery = p.recovery;
                } else {
                    p.recovery = recovery;
                }
                p.preview = self.live.take_snapshot();
                p.usage = model.usage();
                reused = reused.max(p.reused);
                p.reused = reused;
                p.forecast = forecasting.remaining(&p);
                progress(p)
            };
            let result = runner.tracked(&mut store, limits.map(|l| l.batches), &mut report);
            if limits.is_some() {
                let mut task = w.state(selection, &store)?;
                if let Err(reason) = result {
                    if reason != droplingo_model::usage::CALIBRATION_LIMIT
                        || (task.done == 0
                            && store.drafts()?.is_empty()
                            && store.attempts()?.is_empty())
                    {
                        return Err(reason);
                    }
                    task.warnings.push(reason);
                }
                task.calibration = true;
                task.forecast = forecasting.after_sample(&task);
                return Ok(task);
            }
            let translated = result?;
            let mut task = w.state(selection, &store)?;
            if options.mode != "expert" {
                report(TaskProgress::new(
                    selection.count,
                    selection.count,
                    "checking",
                ));
                let count = selection.count;
                let result = self.publish_rows(selection, &mut store, translated, stop, || {
                    report(TaskProgress::new(count, count, "publishing"))
                })?;
                task.installed = true;
                task.warnings = result.warnings;
                review_notice(task.flagged, task.refused, &mut task.warnings);
                mark_published(&mut store, &mut task.warnings);
            }
            Ok(task)
        })
    }

    pub(super) fn publish_rows(
        &self,
        selection: &mut Selection,
        store: &mut Store,
        mut translated: HashMap<usize, String>,
        stop: &dyn Fn() -> bool,
        publishing: impl FnOnce(),
    ) -> Result<Translation, String> {
        if translated.len() != selection.count || selection.count == 0 {
            return Err("还有未翻译的条目，请全部完成后再生成补丁。".into());
        }
        if store.all_refused()? {
            return Err(
                "全部原文均遭拒译或格式校验未通过，已保留本地记录，未替换补丁。请先处理异常条目。"
                    .into(),
            );
        }
        let (game, warnings) = selection.checked(stop)?;
        game.preflight(selection.revision)?;
        let mut map = BTreeMap::new();
        for (id, &index) in selection.unique.iter().enumerate() {
            if stop() {
                return Err(CANCELLED.into());
            }
            let entry = &selection.entries[index];
            let target = translated.remove(&id).ok_or("工作区缺少译文。")?;
            validate(&entry.source, &target)?;
            map.insert(entry.source.clone(), target);
        }
        self.phase
            .compare_exchange(RUNNING, PUBLISHING, SeqCst, SeqCst)
            .map_err(|_| CANCELLED)?;
        publishing();
        let path = patches::publish(selection, &game, store, &map)?;
        Ok(Translation {
            count: map.len(),
            warnings,
            patch: path.to_string_lossy().into_owned(),
        })
    }
}

// The patch is authoritative once published. A failure updating a history
// indicator must not make the user resubmit or pay for an installed patch.
pub(super) fn mark_published(store: &mut Store, warnings: &mut Vec<String>) {
    if store.installed(true).is_err() {
        warnings.push("补丁已安装，但本地任务状态更新失败，请重新扫描。".into());
    }
}
