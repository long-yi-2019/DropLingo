//! Choose a few real batches from the production dependency graph. Never
//! splice lines across branches or charge for a throw-away copy of the task.
use super::*;

#[derive(Clone, Copy, Default, Eq, PartialEq, PartialOrd, Ord)]
struct Stratum {
    kind: u8,
    length: u8,
    markup: u8,
    size: u8,
    review: bool,
}

impl Stratum {
    fn classify(s: &Selection, plan: &Plan, ids: &[usize], review: bool) -> Self {
        let mut kinds = [0usize; 5];
        let mut chars = 0;
        let mut markup = 0;
        let mut focus = false;
        for &id in ids {
            let e = &s.entries[plan.unique[id]];
            kinds[e.kind as usize] += 1;
            let len = e.source.chars().count();
            let controls = e.source.matches(['[', '{']).count();
            chars += len;
            markup += controls;
            focus |= plan.ambiguous(id)
                || len > 140
                || controls > 0
                || matches!(e.kind, Kind::Character | Kind::Choice);
        }
        // A menu may share a batch with ordinary dialogue. Do not lose the
        // rare choice stratum when that dialogue happens to be longer.
        let kind = if kinds[Kind::Choice as usize] > 0 {
            Kind::Choice as u8
        } else {
            kinds.iter().enumerate().max_by_key(|(_, n)| **n).unwrap().0 as u8
        };
        Self {
            kind,
            length: match chars.div_ceil(ids.len()) {
                0..=16 => 0,
                17..=80 => 1,
                _ => 2,
            },
            markup: if markup == 0 {
                0
            } else if markup <= ids.len() {
                1
            } else {
                2
            },
            size: match ids.len() {
                0..=3 => 0,
                4..=12 => 1,
                _ => 2,
            },
            review: review && focus,
        }
    }
}

#[derive(Default)]
struct Group {
    key: Stratum,
    population: i64,
    taken: i64,
}

pub(super) struct Chooser {
    groups: Vec<Group>,
    owner: Vec<usize>,
    population: i64,
    kinds_seen: [bool; 5],
    limit: usize,
    taken: usize,
}

impl Chooser {
    pub(super) fn new<'a>(
        s: &Selection,
        plan: &Plan,
        batches: impl Iterator<Item = &'a [usize]>,
        review: bool,
        limit: usize,
        stop: &dyn Fn() -> bool,
    ) -> Result<Self, String> {
        let mut groups = Vec::new();
        let mut index = BTreeMap::new();
        let mut population = 0;
        let mut owner = vec![0; plan.unique.len()];
        for ids in batches {
            if stop() {
                return Err(CANCELLED.into());
            }
            let key = Stratum::classify(s, plan, ids, review);
            let group = *index.entry(key).or_insert_with(|| {
                groups.push(Group {
                    key,
                    ..Default::default()
                });
                groups.len() - 1
            });
            groups[group].population += 1;
            population += 1;
            owner[ids[0]] = group;
        }
        Ok(Self {
            groups,
            owner,
            population,
            kinds_seen: [false; 5],
            limit,
            taken: 0,
        })
    }

    pub(super) fn full(&self) -> bool {
        self.taken >= self.limit
    }

    // One slot per available stratum, then award extra slots by proportional
    // deficit. When the cap is too small for all strata, cover distinct text
    // kinds first. Within a stratum, spread successive draws over the
    // script (0, 1/2, 1/4, 3/4, 1/8, ...). Only ready batches participate.
    pub(super) fn rank(&self, first: usize) -> (bool, bool, i64, std::cmp::Reverse<usize>) {
        let group = &self.groups[self.owner[first]];
        let extras = self.limit.saturating_sub(self.groups.len()) as i64;
        let deficit = if group.taken == 0 {
            group.population
        } else {
            group.population * extras - (group.taken - 1) * self.population
        };
        let fraction = (group.taken as u32).reverse_bits() as u64;
        let target = ((fraction * self.owner.len() as u64) >> 32) as usize;
        (
            !self.kinds_seen[group.key.kind as usize],
            group.taken == 0,
            deficit,
            std::cmp::Reverse(first.abs_diff(target)),
        )
    }

    pub(super) fn record(&mut self, first: usize) {
        let g = &mut self.groups[self.owner[first]];
        self.kinds_seen[g.key.kind as usize] = true;
        g.taken += 1;
        self.taken += 1;
    }
}

// A trial only creates a new checkpoint. The expert editor creates an empty
// task on entry, so resume its exact settings without replacing any rows.
pub(super) fn intent(w: &Workspace, s: &Selection, options: &Options) -> Result<Intent, String> {
    if s.revision.is_some() {
        return Err("已有汉化补丁，无法在此游戏上开始试译。".into());
    }
    if options.mode == "expert" {
        let store = w.open(s, "expert")?;
        if let Some(state) = store.status()? {
            if state.done != 0 || !store.drafts()?.is_empty() {
                return Err("已有译文或草稿，请直接继续任务。".into());
            }
            return Ok(Intent::Resume);
        }
    }
    Ok(Intent::Create)
}
