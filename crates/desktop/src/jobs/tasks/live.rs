//! Transient, opt-in snapshots of committed translations. This lock is
//! independent of selection and is never held across I/O or an IPC callback.
use super::*;
use crate::store::{
    recovery::{FAILED, QUEUED},
    REFUSED_INITIAL, REFUSED_POLISH, REFUSED_REVIEW,
};

const ROW_LIMIT: usize = 8;
const NOT_RUNNING: &str = "当前没有正在翻译的任务。";

#[derive(Clone, Debug, Serialize)]
pub struct PreviewLine {
    pub id: usize,
    pub speaker: Option<String>,
    pub source: String,
    pub target: String,
}

fn excerpt(text: &str, limit: usize) -> String {
    match text.char_indices().nth(limit) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

#[derive(Default)]
enum State {
    #[default]
    Inactive,
    Hidden,
    Showing {
        recent: Vec<PreviewLine>,
        changed: bool,
    },
}

impl State {
    fn set(&mut self, enabled: bool) {
        if !enabled {
            *self = Self::Hidden;
        } else if !matches!(self, Self::Showing { .. }) {
            *self = Self::Showing {
                recent: Vec::with_capacity(ROW_LIMIT),
                changed: false,
            };
        }
    }
}

#[derive(Default)]
pub(in crate::jobs) struct Stream(Mutex<State>);

pub(super) struct Session<'a>(&'a Mutex<State>);
impl Drop for Session<'_> {
    fn drop(&mut self) {
        if let Ok(mut state) = self.0.lock() {
            *state = State::Inactive;
        }
    }
}

impl Jobs {
    pub fn set_preview(&self, enabled: bool) -> Result<(), String> {
        let mut state = self.live.0.lock().map_err(|_| NOT_RUNNING)?;
        if matches!(*state, State::Inactive) {
            return Err(NOT_RUNNING.to_owned());
        }
        state.set(enabled);
        Ok(())
    }
}

impl Stream {
    pub(super) fn start(&self, enabled: bool) -> Session<'_> {
        if let Ok(mut state) = self.0.lock() {
            state.set(enabled);
        }
        Session(&self.0)
    }

    pub(super) fn record<'a>(&self, rows: &[Update], entry: impl Fn(usize) -> &'a Entry) {
        let Ok(mut state) = self.0.lock() else { return };
        let State::Showing { recent, changed } = &mut *state else {
            return;
        };
        for row in rows {
            if matches!(
                row.issue.as_str(),
                REFUSED_INITIAL | REFUSED_REVIEW | REFUSED_POLISH | QUEUED | FAILED
            ) {
                continue;
            }
            let original = entry(row.id);
            if row.target == original.source || row.target.trim().is_empty() {
                continue;
            }
            // Repaired or polished lines replace the earlier version of the
            // same key. The order reflects commits, not request dispatches.
            recent.retain(|r| r.id != row.id);
            if recent.len() == ROW_LIMIT {
                recent.remove(0);
            }
            recent.push(PreviewLine {
                id: row.id,
                speaker: original.speaker.as_deref().map(|name| excerpt(name, 64)),
                source: excerpt(&original.source, 400),
                target: excerpt(&row.target, 400),
            });
            *changed = true;
        }
    }

    // No text for a hidden stream, duplicate progress events or cooldown ticks.
    pub(super) fn take_snapshot(&self) -> Vec<PreviewLine> {
        let Ok(mut state) = self.0.lock() else {
            return Vec::new();
        };
        match &mut *state {
            State::Showing { recent, changed } if *changed => {
                *changed = false;
                recent.clone()
            }
            _ => Vec::new(),
        }
    }
}
