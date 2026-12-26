//! A gate per desktop task, shared by all HTTP workers. No worker holds the
//! state lock while sleeping, performing I/O, or parsing model output.
use super::OpenAiTranslator;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, MutexGuard},
    thread,
    time::{Duration, Instant},
};

const STOP: &str = "模型服务连续异常，恢复探测未成功。任务已暂停，请检查服务后继续。";

#[derive(Default)]
enum Mode {
    #[default]
    Ready,
    Cooling(Instant),
    Probe,
    Halted(String),
}

#[derive(Default)]
struct State {
    mode: Mode,
    epoch: u64,
    probes: usize,
    failures: usize,
    recent: VecDeque<bool>,
}

#[derive(Clone)]
pub(super) struct Circuit {
    threshold: usize,
    cooldown: Duration,
    state: Arc<Mutex<State>>,
}

pub(super) enum Event {
    Good,
    Failed,
    Wait(Duration),
    // Repairs are correlated with their original batch. Don't count their
    // output again in the window. They still have to obey the HTTP gate.
    Skip,
    Halt(String),
}

pub(super) struct Permit {
    gate: Circuit,
    epoch: u64,
    probe: bool,
}

impl Circuit {
    fn new(threshold: usize, cooldown: Duration) -> Self {
        Self {
            threshold: threshold.clamp(1, 10),
            cooldown,
            state: Arc::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn wait(&self) -> u64 {
        match self.lock().mode {
            Mode::Cooling(until) => until
                .saturating_duration_since(Instant::now())
                .as_millis()
                .div_ceil(1000) as u64,
            Mode::Probe => 1,
            _ => 0,
        }
    }

    pub(super) fn enter(&self, cancelled: &dyn Fn() -> bool) -> Result<Permit, String> {
        loop {
            if cancelled() {
                return Err(droplingo_core::CANCELLED.into());
            }
            let mut s = self.lock();
            let probe = match &s.mode {
                Mode::Halted(reason) => return Err(reason.clone()),
                Mode::Ready => false,
                Mode::Cooling(until) if *until <= Instant::now() => {
                    s.mode = Mode::Probe;
                    true
                }
                _ => {
                    drop(s);
                    thread::sleep(Duration::from_millis(25));
                    continue;
                }
            };
            return Ok(Permit {
                gate: self.clone(),
                epoch: s.epoch,
                probe,
            });
        }
    }

    pub(super) fn attempts(&self) -> usize {
        self.threshold + 2
    }
}

impl Permit {
    pub(super) fn report(self, event: Event) -> Result<(), String> {
        let mut s = self.gate.lock();
        if let Event::Halt(reason) = event {
            s.mode = Mode::Halted(reason);
            return Ok(());
        }
        // Replies from workers that entered before a trip cannot reopen it.
        if s.epoch != self.epoch || matches!(s.mode, Mode::Halted(_)) {
            // A later server deadline is still binding across epochs.
            if let Event::Wait(delay) = event {
                let next = Instant::now() + delay;
                match &mut s.mode {
                    Mode::Halted(_) => {}
                    Mode::Cooling(until) => *until = next.max(*until),
                    Mode::Ready | Mode::Probe => {
                        s.mode = Mode::Cooling(next);
                        s.epoch += 1;
                    }
                }
            }
            return Ok(());
        }
        let delayed = if let Event::Wait(d) = event {
            Some(d)
        } else {
            None
        };
        let failed = delayed.is_some() || matches!(event, Event::Failed);
        let cooldown = self.gate.cooldown.max(delayed.unwrap_or_default());
        if self.probe {
            s.epoch += 1;
            if !failed {
                s.mode = Mode::Ready;
                s.probes = 0;
                s.failures = 0;
                s.recent.clear();
            } else {
                s.probes += 1;
                if s.probes >= 2 {
                    s.mode = Mode::Halted(STOP.into());
                    return Err(STOP.into());
                }
                s.mode = Mode::Cooling(Instant::now() + cooldown);
            }
        } else if !matches!(event, Event::Skip) {
            if s.recent.len() == 10 {
                s.recent.pop_front();
            }
            s.recent.push_back(failed);
            s.failures = if failed { s.failures + 1 } else { 0 };
            if delayed.is_some()
                || s.failures >= self.gate.threshold
                || (s.recent.len() == 10 && s.recent.iter().filter(|&&v| v).count() >= 5)
            {
                s.mode = Mode::Cooling(Instant::now() + cooldown);
                s.epoch += 1;
            }
        }
        Ok(())
    }
}

// A cancelled probe, or one that could not reserve the optional repair
// allowance, must not leave other workers waiting forever.
impl Drop for Permit {
    fn drop(&mut self) {
        if self.probe {
            let mut s = self.gate.lock();
            if s.epoch == self.epoch && matches!(s.mode, Mode::Probe) {
                s.mode = Mode::Cooling(Instant::now());
            }
        }
    }
}

#[derive(Default, Clone)]
pub(super) struct Deferred(Arc<Mutex<Option<Permit>>>);

impl Deferred {
    pub(super) fn hold(&self, permit: Permit) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(permit);
    }

    fn take(&self) -> Option<Permit> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
}

impl OpenAiTranslator {
    /// Configure once before cloning the client for concurrent workers.
    pub fn with_circuit(mut self, threshold: usize) -> Self {
        self.circuit = Some(Circuit::new(threshold, Duration::from_secs(30)));
        self
    }

    pub fn circuit_wait(&self) -> u64 {
        self.circuit.as_ref().map_or(0, Circuit::wait)
    }

    /// Delay classifying HTTP 200 until the returned rows have been checked.
    /// Repairs and single-row validation failures cannot trip the batch gate.
    pub(super) fn resilient_lines(
        &self,
        context: &serde_json::Value,
        cancelled: &dyn Fn() -> bool,
        run: impl FnOnce(&Self) -> Result<Vec<Option<String>>, String>,
    ) -> Result<Vec<Option<String>>, String> {
        if cancelled() {
            return Err(droplingo_core::CANCELLED.into());
        }
        let mut client = self.clone();
        client.repair = context["repair"] == true;
        // Also marks per-row validation on unmetered/offline clients.
        client.deferred = Some(Deferred::default());
        let result = run(&client);
        if let Some(permit) = client.deferred.as_ref().and_then(Deferred::take) {
            let event = match &result {
                // The half-open gate must see the real result of a grouped
                // recovery probe, even when it was a queued repair.
                _ if client.repair && !permit.probe => Event::Skip,
                Ok(rows) if rows.len() > 1 && rows.iter().all(|r| r.as_deref() == Some("")) => {
                    Event::Failed
                }
                Err(_) => Event::Failed,
                _ => Event::Good,
            };
            permit.report(event)?;
        }
        result
    }
}

#[cfg(test)]
mod tests;
