//! Indicative cold-start totals. Never use these figures to authorize or
//! account for real traffic. The live meter enforces the user's limits.
use super::*;
use droplingo_model::{Options, Plan};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, Serialize)]
pub struct Estimate {
    pub requests: u64,
    pub input: u64,
    pub output: u64,
    pub tokens: u64,
    pub seconds: u64,
    pub problem: String,
}

pub(super) fn defaults(
    scan: &Scan,
    analysis: usize,
    stop: &dyn Fn() -> bool,
) -> Result<BTreeMap<&'static str, Estimate>, String> {
    let mut list = BTreeMap::new();
    for mode in ["fast", "quality", "expert"] {
        let opts = Options {
            mode: mode.into(),
            concurrency: if mode == "expert" { 1 } else { 2 },
            review: mode == "quality",
            ..Default::default()
        };
        let result = match Plan::new_cancellable(&scan.entries, &scan.scenes, &opts, stop) {
            Ok(plan) => estimate(scan, &plan, &opts, analysis),
            Err(problem) => Estimate {
                problem,
                ..Default::default()
            },
        };
        if stop() {
            return Err(SCAN_CANCELLED.into());
        }
        list.insert(mode, result);
    }
    Ok(list)
}

// Historical English samples and offline plans provide per-request overheads.
// Count actual batches, not just rows divided by the maximum batch size.
// Unseen target errors, user terms, retries and local reuse are unpredictable.
fn estimate(scan: &Scan, plan: &Plan, opts: &Options, analysis: usize) -> Estimate {
    let mut review_calls = 0;
    let mut review_items = 0;
    let mut body = 0;
    let mut reviewed = 0;
    let mut draft = 0;
    let mut second_draft = 0;
    for batch in &plan.batches {
        let before = review_items;
        for &id in &batch.ids {
            let entry = &scan.entries[plan.unique[id]];
            let mut ascii = 0u64;
            let mut foreign = 0u64;
            for ch in entry.source.chars() {
                if ch.is_ascii() {
                    ascii += 1
                } else {
                    foreign += 1
                }
            }
            let text = ascii.div_ceil(4) + foreign;
            let answer = 9 + ascii.div_ceil(5) + foreign.div_ceil(2);
            body += text;
            draft += answer;
            if opts.review
                && (plan.ambiguous(id)
                    || matches!(
                        entry.kind,
                        droplingo_core::Kind::Choice | droplingo_core::Kind::Character
                    )
                    || entry.source.contains(['[', '{'])
                    || ascii + foreign > 140)
            {
                review_items += 1;
                reviewed += text;
                second_draft += answer;
            }
        }
        review_calls += u64::from(before != review_items);
    }
    let batches = plan.batches.len() as u64;
    let analysis = if opts.mode == "quality" {
        analysis as u64
    } else {
        0
    };
    let requests = analysis + batches + review_calls;
    let rows = plan.unique.len() as u64;
    let initial = if opts.mode == "fast" { 620 } else { 920 };
    let input = analysis * 1670
        + batches * initial
        + rows * 32
        + body
        + review_calls * 1000
        + review_items * 57
        + reviewed
        + second_draft;
    let output = analysis * 365 + draft + second_draft;
    // Analysis is serial. Leave some headroom for warmup and route dependencies.
    let work_ms = (batches + review_calls) * 400 + (draft + second_draft) * 6;
    let effective = if opts.concurrency == 1 { 10 } else { 15 };
    let seconds = (analysis * 2150 + work_ms * 10 / effective).div_ceil(1000);
    Estimate {
        requests,
        input,
        output,
        tokens: input + output,
        seconds,
        problem: String::new(),
    }
}
