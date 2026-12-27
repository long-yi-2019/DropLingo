use super::*;
use crate::store::recovery::{FAILED, QUEUED};
use droplingo_model::usage::REPAIR_LIMIT;

pub(super) fn accepted(item: &Entry, text: &Option<String>) -> bool {
    text.as_deref()
        .is_none_or(|s| validate(&item.source, s).is_ok())
}

impl Runner<'_> {
    // Requests are always rebuilt from original indices. Never guess the ID of
    // an out-of-order or malformed answer, and never persist an invalid draft.
    fn subset(
        &self,
        ids: &[usize],
        items: &[Entry],
        translated: &HashMap<usize, String>,
        repair: bool,
    ) -> Result<Vec<Option<String>>, String> {
        self.check()?;
        let mut ctx = self
            .plan
            .context(&self.selection.entries, ids, self.options, translated);
        ctx["protectControls"] = Value::Bool(repair || !self.options.study_plain_first_pass);
        if repair {
            ctx["repair"] = Value::Bool(true);
            if items
                .iter()
                .any(|e| e.source.bytes().any(|b| b.is_ascii_digit()))
            {
                ctx["preserveDigits"] = Value::Bool(true);
            }
        }
        match self.model.lines(items, &ctx, None, self.stop) {
            Ok(out) if out.len() == items.len() => Ok(out),
            Ok(out) if out.len() > items.len() => Err("模型返回的译文条数不符。".into()),
            Ok(_) => Ok(vec![Some(String::new()); items.len()]),
            Err(e) if droplingo_model::incomplete_response(&e) => {
                Ok(vec![Some(String::new()); items.len()])
            }
            Err(e) => Err(e),
        }
    }

    pub(super) fn request(
        &self,
        ids: &[usize],
        items: &[Entry],
        translated: &HashMap<usize, String>,
        checkpoint: &mut impl FnMut(ReviewCheckpoint) -> Result<(), String>,
    ) -> Result<Vec<Option<String>>, String> {
        let mut out = vec![Some(String::new()); ids.len()];
        let mut used: Vec<usize> = ids
            .iter()
            .map(|id| self.attempts.get(id).copied().unwrap_or(0))
            .collect();
        let fresh: Vec<_> = (0..ids.len())
            .filter(|&i| !self.attempts.contains_key(&ids[i]))
            .collect();
        if !fresh.is_empty() {
            let batch: Vec<_> = fresh.iter().map(|&i| ids[i]).collect();
            let rows: Vec<_> = fresh.iter().map(|&i| items[i].clone()).collect();
            for (i, text) in fresh
                .into_iter()
                .zip(self.subset(&batch, &rows, translated, false)?)
            {
                out[i] = text;
            }
        }
        // Completed siblings and per-line counters share a checkpoint before
        // every extra request, including the first request after a restart.
        loop {
            let missing: Vec<_> = (0..ids.len())
                .filter(|&i| !accepted(&items[i], &out[i]))
                .collect();
            if missing.is_empty() {
                break;
            }
            let mut group: Vec<usize> = missing
                .iter()
                .copied()
                .filter(|&i| used[i] == 0 && self.options.repair_retries > 0)
                .collect();
            if group.is_empty() {
                if let Some(&i) = missing
                    .iter()
                    .find(|&&i| used[i] < self.options.repair_retries)
                {
                    group.push(i);
                }
            }
            let mut point = ReviewCheckpoint {
                repairing: true,
                ..Default::default()
            };
            for (i, &id) in ids.iter().enumerate() {
                match &out[i] {
                    None => point.declined.push(Update {
                        id,
                        target: self.entry(id).source.clone(),
                        issue: REFUSED_INITIAL.into(),
                        locked: false,
                    }),
                    Some(t) if accepted(&items[i], &out[i]) => point.drafts.push((id, t.clone())),
                    _ => point
                        .attempts
                        .push((id, used[i] + usize::from(group.contains(&i)))),
                }
            }
            checkpoint(point)?;
            if group.is_empty() {
                break;
            }
            let batch: Vec<_> = group.iter().map(|&i| ids[i]).collect();
            let rows: Vec<_> = group.iter().map(|&i| items[i].clone()).collect();
            match self.subset(&batch, &rows, translated, true) {
                Err(e) if e == REPAIR_LIMIT => break,
                Err(e) => return Err(e),
                Ok(got) => {
                    for (i, text) in group.into_iter().zip(got) {
                        used[i] += 1;
                        out[i] = text;
                    }
                }
            }
        }
        for (item, text) in items.iter().zip(&mut out) {
            if !accepted(item, text) {
                *text = Some(String::new())
            }
        }
        Ok(out)
    }

    pub(super) fn drain_repairs(
        &self,
        store: &mut Store,
        translated: &mut HashMap<usize, String>,
        progress: &mut impl FnMut(TaskProgress),
    ) -> Result<(), String> {
        let ids = store.repair_queue()?;
        let mut exhausted = false;
        for (n, id) in ids.into_iter().enumerate() {
            self.check()?;
            let entry = self.entry(id);
            let mut row = Update {
                id,
                target: entry.source.clone(),
                issue: FAILED.into(),
                locked: false,
            };
            if !exhausted {
                self.progress(store, progress, "repairing", n, None)?;
                let mut e = entry.clone();
                e.source = self.rules.pre(entry)?;
                // Commit the fallback before the last send. If the process
                // dies after the provider accepts it, only an explicit user
                // action can send this row again.
                self.check()?;
                let used = self.options.repair_retries + 1;
                store.checkpoint_repair(&[], std::slice::from_ref(&row), &[(id, used)])?;
                match self.subset(&[id], std::slice::from_ref(&e), translated, true) {
                    Err(e) if e == REPAIR_LIMIT => exhausted = true,
                    Err(e) => return Err(e),
                    Ok(mut values) => match values.pop().unwrap() {
                        None => row.issue = REFUSED_INITIAL.into(),
                        Some(t) if validate(&e.source, &t).is_ok() => {
                            row.target = self.rules.post(entry, &t)?;
                            row.issue = self.issues(id, &row.target, translated);
                        }
                        _ => {}
                    },
                }
            }
            store.save_auto(std::slice::from_ref(&row), &[], None)?;
            self.record(std::slice::from_ref(&row));
            translated.insert(id, row.target);
        }
        Ok(())
    }
    pub(super) fn failed_issue(&self) -> &'static str {
        if self.options.auto_repair {
            QUEUED
        } else {
            FAILED
        }
    }
}
