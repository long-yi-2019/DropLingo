//! Dependencies are derived from the actual predecessor graph. The first
//! line of a label may depend on a later line in a different script.
use super::*;
use std::collections::BTreeSet;
use std::time::Duration;

#[derive(Default)]
struct Batch {
    ids: Vec<usize>,
    dependents: Vec<usize>,
    incoming: usize,
    language: u8,
    group: usize,
}

pub(super) struct Schedule {
    batches: Vec<Batch>,
    waiting: BTreeSet<usize>,
    ready: BTreeSet<usize>,
    in_flight: Vec<usize>,
    last: u8,
    group: usize,
    window: Window,
}

#[derive(Debug)]
struct Window {
    limit: usize,
    width: usize,
    warmup: bool,
    second: bool,
    latency: Option<Duration>,
}
// Use only the current wave's trustworthy translation samples. An absent
// sample (local replay or no provider data) is not a measured miss.
pub(super) fn difference(
    before: Option<(u64, u64)>,
    after: Option<(u64, u64)>,
) -> Option<(u64, u64)> {
    let (input, hits) = after?;
    let (old, prior) = before.unwrap_or_default();
    let input = input.checked_sub(old)?;
    let hits = hits.checked_sub(prior)?;
    (input > 0 && hits <= input).then_some((input, hits))
}

impl Window {
    fn observe(
        &mut self,
        throttled: bool,
        elapsed: Duration,
        parallel: bool,
        sample: Option<(u64, u64)>,
    ) {
        let slow = parallel
            && self
                .latency
                .is_some_and(|d| elapsed > d.saturating_mul(3) && elapsed > Duration::from_secs(2));
        if throttled || slow {
            self.width = (self.width / 2).max(1);
        } else if self.warmup {
            self.width = 2.min(self.limit);
        } else {
            self.width = (self.width + 1).min(self.limit);
        }
        // At most one additional, useful batch before opening the window.
        self.warmup = self.warmup && !self.second && !throttled && matches!(sample, Some((_, 0)));
        self.second = self.warmup;
        if !throttled {
            self.latency = Some(
                self.latency
                    .map_or(elapsed, |previous| (previous * 3 + elapsed) / 4),
            );
        }
    }
}
impl Schedule {
    pub(super) fn new(
        s: &Selection,
        plan: &Plan,
        options: &Options,
        translated: &HashMap<usize, String>,
        stop: &dyn Fn() -> bool,
    ) -> Result<Self, String> {
        let mut batches = Vec::<Batch>::new();
        let mut owner = vec![None; s.entries.len()];
        for b in &plan.batches {
            if stop() {
                return Err(CANCELLED.into());
            }
            let mut batch = Batch::default();
            for &id in &b.ids {
                if translated.contains_key(&id) {
                    continue;
                }
                let pos = plan.unique[id];
                let entry = &s.entries[pos];
                owner[pos] = Some(batches.len());
                batch.ids.push(id);
                if entry.kind == Kind::Character {
                    batch.language = 4;
                } else if batch.language != 4 {
                    batch.language |= if entry
                        .source
                        .contains(|c| ('\u{3040}'..='\u{30ff}').contains(&c))
                    {
                        2
                    } else {
                        1
                    };
                }
            }
            if !batch.ids.is_empty() {
                batch.group = plan.prefix_group(batch.ids[0]);
                if batch.group != 0
                    && batch
                        .ids
                        .iter()
                        .any(|&id| plan.prefix_group(id) != batch.group)
                {
                    batch.group = 0;
                }
                batches.push(batch)
            }
        }
        let mut last = HashMap::new();
        let mut waiting = BTreeSet::new();
        let mut ready = BTreeSet::new();
        for i in 0..batches.len() {
            if stop() {
                return Err(CANCELLED.into());
            }
            waiting.insert(i);
            let mut sources = HashSet::new();
            for &id in &batches[i].ids {
                let pos = plan.unique[id];
                let scene = &s.scenes[pos];
                if let Some(prev) = last.insert(scene.branch, i) {
                    if prev != i {
                        sources.insert(prev);
                    }
                }
                // Walk over occurrences deduplicated by the patch key. A
                // submitted predecessor is already a valid stopping point.
                let mut cursor = scene.previous;
                for _ in 0..128 {
                    let Some(prev) = cursor else { break };
                    if let Some(parent) = owner[prev] {
                        if parent != i {
                            sources.insert(parent);
                        }
                        break;
                    }
                    cursor = s.scenes[prev].previous;
                }
            }
            batches[i].incoming = sources.len();
            if sources.is_empty() {
                ready.insert(i);
            }
            for parent in sources {
                batches[parent].dependents.push(i);
            }
        }
        let limit = options.concurrency;
        let warmup = options.warmup && limit > 1 && batches.len() >= 3;
        Ok(Self {
            batches,
            waiting,
            ready,
            in_flight: Vec::new(),
            last: 0,
            group: 0,
            window: Window {
                limit,
                width: if warmup { 1 } else { limit },
                warmup,
                second: false,
                latency: None,
            },
        })
    }

    pub(super) fn batches(&self) -> impl Iterator<Item = &[usize]> {
        self.batches.iter().map(|batch| batch.ids.as_slice())
    }

    // Unlike a full run, a short sample has no need to break dependency
    // cycles. Stop when the ready queue empties. A single in-flight batch
    // keeps the trial request limit independent of the usual parallel width.
    pub(super) fn take_sample(&mut self, chooser: &mut sampling::Chooser) -> Vec<Vec<usize>> {
        if chooser.full() {
            return Vec::new();
        }
        let Some(&idx) = self
            .ready
            .iter()
            .min_by_key(|&&i| std::cmp::Reverse(chooser.rank(self.batches[i].ids[0])))
        else {
            return Vec::new();
        };
        self.ready.remove(&idx);
        self.waiting.remove(&idx);
        self.in_flight.push(idx);
        let ids = std::mem::take(&mut self.batches[idx].ids);
        chooser.record(ids[0]);
        vec![ids]
    }

    pub(super) fn take(&mut self) -> Vec<Vec<usize>> {
        let mut wave = Vec::new();
        let cycle = self.ready.is_empty();
        let limit = if self.window.warmup || cycle {
            1
        } else {
            self.window.width
        };
        while wave.len() < limit {
            let Some(&first) = self.ready.first().or_else(|| self.waiting.first()) else {
                break;
            };
            if !wave.is_empty() && (self.ready.is_empty() || self.batches[first].language == 4) {
                break;
            }
            let idx = if cycle
                || self.last == 0
                || self.window.limit == 1
                || self.batches[first].language == 4
            {
                first
            } else {
                // Bounded lookahead avoids sorting all outstanding work
                // on each step while favoring the same prompt prefix.
                self.ready
                    .iter()
                    .take(12)
                    .take_while(|&&k| self.batches[k].language != 4)
                    .copied()
                    .min_by_key(|&k| {
                        (
                            self.batches[k].language != self.last,
                            self.group != 0 && self.batches[k].group != self.group,
                        )
                    })
                    .unwrap_or(first)
            };
            self.ready.remove(&idx);
            self.waiting.remove(&idx);
            self.in_flight.push(idx);
            self.last = self.batches[idx].language;
            self.group = self.batches[idx].group;
            wave.push(std::mem::take(&mut self.batches[idx].ids));
            if self.last == 4 {
                break;
            }
        }
        wave
    }
    pub(super) fn complete(
        &mut self,
        throttled: bool,
        elapsed: Duration,
        sample: Option<(u64, u64)>,
    ) {
        self.window
            .observe(throttled, elapsed, self.in_flight.len() > 1, sample);
        for parent in self.in_flight.drain(..) {
            for child in std::mem::take(&mut self.batches[parent].dependents) {
                self.batches[child].incoming -= 1;
                if self.batches[child].incoming == 0 && self.waiting.contains(&child) {
                    self.ready.insert(child);
                }
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn warmup_is_bounded_and_only_a_measured_miss_adds_a_second_round() {
        for (sample, second) in [
            (None, false),
            (Some((100, 64)), false),
            (Some((100, 0)), true),
        ] {
            let mut w = Window {
                limit: 6,
                width: 6,
                warmup: true,
                latency: None,
                second: false,
            };
            w.observe(false, Duration::from_secs(1), false, sample);
            assert_eq!(w.warmup, second);
            if second {
                w.observe(false, Duration::from_secs(1), false, sample);
            }
            assert!(!w.warmup);
            assert_eq!(w.width, 2);
            w.observe(false, Duration::from_secs(1), true, sample);
            assert_eq!(w.width, 3);
        }
        assert_eq!(difference(Some((90, 33)), Some((210, 33))), Some((120, 0)));
        assert_eq!(difference(None, Some((120, 50))), Some((120, 50)));
        assert_eq!(difference(Some((90, 33)), Some((90, 33))), None);
    }
    #[test]
    fn prefer_matching_chapter_only_within_ready_window() {
        let mut work = Schedule {
            waiting: (0..5).collect(),
            ready: [0, 1, 2, 4].into_iter().collect(),
            in_flight: vec![],
            batches: [1, 2, 1, 1, 3]
                .into_iter()
                .enumerate()
                .map(|(id, group)| Batch {
                    language: 1,
                    group,
                    ids: vec![id],
                    ..Default::default()
                })
                .collect(),
            last: 0,
            group: 0,
            window: Window {
                limit: 3,
                width: 3,
                warmup: false,
                second: false,
                latency: None,
            },
        };
        assert_eq!(work.take(), [vec![0], vec![2], vec![1]]);
        assert!(work.waiting.contains(&3));
    }
    #[test]
    fn backoff_halves_concurrency_and_recovers_gradually() {
        let mut w = Window {
            width: 6,
            limit: 6,
            warmup: false,
            second: false,
            latency: None,
        };
        w.observe(false, Duration::from_secs(1), false, None);
        w.observe(true, Duration::from_secs(1), true, None);
        assert_eq!(w.width, 3);
        w.observe(false, Duration::from_secs(1), true, None);
        assert_eq!(w.width, 4);
        w.observe(false, Duration::from_secs(5), true, None);
        assert_eq!(w.width, 2);
        for _ in 0..8 {
            w.observe(false, Duration::from_secs(1), true, None);
        }
        assert_eq!(w.width, 6);
    }
}
