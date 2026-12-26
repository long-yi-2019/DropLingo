//! Read-only replay of the historical V0.6.1/V0.7 and V0.8.2 trial ledgers.
//! Scores conditional on request counts and stages, not end-to-end wall time.
//! The ledgers have no source-to-request mapping. Rebuild cold per-stage means
//! from source-only plans. Never use held-out input/output counts as features.
use droplingo_model::forecast::{Actual, Features, Prediction, Predictor};

const BLOCK: usize = 4;
#[derive(Clone, Copy)]
struct Request {
    scope: usize,
    shape: Features,
    actual: Actual,
}
#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct Total {
    ms: f64,
    yuan: f64,
}

impl Total {
    fn add(&mut self, ms: f64, input: f64, output: f64, cached: f64) {
        self.ms += ms;
        self.yuan += ((input - cached) * 2. + cached * 0.04 + output * 8.) / 1e6;
    }
    fn forecast(&mut self, p: Prediction) {
        self.add(p.ms, p.input, p.output, p.cached.unwrap_or_default())
    }
}

fn predict_blocks(rows: &[Request], split: usize) -> Vec<[Total; 3]> {
    let cold = Predictor::default();
    let mut fitted: [Predictor; 4] = Default::default();
    for row in &rows[..split] {
        fitted[row.scope].observe(row.shape, row.actual);
    }
    let mut online = fitted.clone();
    let mut result = Vec::new();
    for block in rows[split..].chunks(BLOCK) {
        let mut values = [Total::default(); 3];
        for row in block {
            values[0].forecast(cold.predict(row.shape));
            values[1].forecast(fitted[row.scope].predict(row.shape));
            values[2].forecast(online[row.scope].predict(row.shape));
        }
        result.push(values);
        for row in block {
            online[row.scope].observe(row.shape, row.actual);
        }
    }
    result
}

use droplingo_core::{Game, Kind};
use droplingo_model::{Options, Plan};
use rusqlite::{Connection, OpenFlags};
use serde::Deserialize;
use std::{fs, path::Path};

// The scan and default plan contain only source features, even for rows in
// the holdout. Recreate V0.8.2 quality-mode heuristics without reading drafts.
fn means(project: &Path) -> Result<[Features; 2], String> {
    let scan = Game::open(project)?.scan()?;
    let options = Options {
        mode: "quality".into(),
        review: true,
        concurrency: 2,
        ..Default::default()
    };
    let plan = Plan::new(&scan.entries, &scan.scenes, &options)?;
    let mut totals = [Features::default(); 2];
    let mut counts = [0u64; 2];
    for batch in &plan.batches {
        let mut seen = [false; 2];
        for &id in &batch.ids {
            let e = &scan.entries[plan.unique[id]];
            let len = e.source.chars().count() as u64;
            let ascii = e.source.chars().filter(|c| c.is_ascii()).count() as u64;
            let other = len - ascii;
            let body = ascii.div_ceil(4) + other;
            let answer = 9 + ascii.div_ceil(5) + other.div_ceil(2);
            let review = plan.ambiguous(id)
                || matches!(e.kind, Kind::Choice | Kind::Character)
                || e.source.contains(['[', '{'])
                || len > 140;
            for k in 0..=usize::from(review) {
                seen[k] = true;
                let sum = &mut totals[k];
                sum.input += (body + if k == 0 { 32 } else { 57 + answer }) as f64;
                sum.output += answer as f64;
                sum.rows += 1;
                sum.chars += len;
            }
        }
        for k in 0..2 {
            counts[k] += u64::from(seen[k]);
        }
    }
    for (k, stats) in totals.iter_mut().enumerate() {
        // Reviews can also be triggered by detected issues absent from a scan.
        if counts[k] == 0 {
            return Err("No baseline for this fixture".into());
        }
        stats.input = stats.input / counts[k] as f64 + if k == 0 { 920. } else { 1000. };
        stats.output /= counts[k] as f64;
        stats.rows = stats.rows.div_ceil(counts[k]);
        stats.chars = stats.chars.div_ceil(counts[k]);
        stats.ms = 400. + stats.output * 6.;
    }
    Ok(totals)
}

#[derive(Deserialize)]
struct Run {
    name: String,
    from: u64,
    to: u64,
}

fn load(base: &Path, trial: bool) -> Result<Vec<Request>, Box<dyn std::error::Error>> {
    let (db, runs) = if trial {
        // Direct generation only. The first five requests used a different setting.
        (
            "v082.db",
            vec![Run {
                name: "trial".into(),
                from: 6,
                to: 22,
            }],
        )
    } else {
        (
            "usage.db",
            serde_json::from_slice::<Vec<Run>>(&fs::read(base.join("results.json"))?)?,
        )
    };
    let ledger = Connection::open_with_flags(base.join(db), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut request=ledger.prepare("SELECT task,input,output,cached,ms FROM requests WHERE id BETWEEN ?1 AND ?2 AND task IN ('translate','review') AND ms IS NOT NULL ORDER BY id")?;
    let mut rows = Vec::new();
    let mut last = 0;
    for run in runs {
        if run.from <= last
            || run.to < run.from
            || !run
                .name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-')
        {
            return Err("Invalid replay manifest".into());
        }
        last = run.to;
        let shapes = means(&base.join(format!("{}.workspace/copy", run.name)))?;
        let language = usize::from(run.name.split('-').any(|s| s == "ja"));
        for row in request.query_map([run.from, run.to], |r| {
            let stage = usize::from(r.get::<_, String>(0)? == "review");
            Ok(Request {
                scope: language * 2 + stage,
                shape: shapes[stage],
                actual: Actual {
                    input: r.get(1)?,
                    output: r.get(2)?,
                    cached: r.get(3)?,
                    ms: r.get(4)?,
                },
            })
        })? {
            rows.push(row?);
        }
    }
    if rows.len() < 2 {
        return Err("Not enough settled requests".into());
    }
    Ok(rows)
}

fn report(label: &str, rows: &[Request], percent: usize) {
    let cut = (rows.len() * percent).div_ceil(100);
    let pred = predict_blocks(rows, cut);
    let mut measured = Total::default();
    let mut sums = [Total::default(); 3];
    let mut abs = [Total::default(); 3];
    for (chunk, forecasts) in rows[cut..].chunks(BLOCK).zip(pred) {
        let mut actual = Total::default();
        for r in chunk {
            let a = r.actual;
            actual.add(
                a.ms as f64,
                a.input as f64,
                a.output as f64,
                a.cached.unwrap_or_default() as f64,
            );
        }
        measured.ms += actual.ms;
        measured.yuan += actual.yuan;
        for i in 0..3 {
            sums[i].ms += forecasts[i].ms;
            sums[i].yuan += forecasts[i].yuan;
            abs[i].ms += (forecasts[i].ms - actual.ms).abs();
            abs[i].yuan += (forecasts[i].yuan - actual.yuan).abs();
        }
    }
    for (i, method) in ["fixed", "frozen", "online"].iter().enumerate() {
        println!(
            "{label},{cut},{},{method},{:.1},{:.1},{:.1},{:.1}",
            rows.len() - cut,
            (sums[i].ms / measured.ms - 1.).abs() * 100.,
            (sums[i].yuan / measured.yuan - 1.).abs() * 100.,
            abs[i].ms / measured.ms * 100.,
            abs[i].yuan / measured.yuan * 100.
        );
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
    println!("ledger,train,test,method,time_ARE%,cost_ARE%,time_block_WAPE%,cost_block_WAPE%");
    for (label, dir) in [
        ("0.6.1", "v061-live"),
        ("0.7", "v07-live"),
        ("0.8.2", "v082-trial"),
    ] {
        let rows = load(&target.join(dir), label == "0.8.2")?;
        for percent in [10, 50] {
            report(label, &rows, percent);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(scope: usize, ms: u64) -> Request {
        Request {
            scope,
            shape: Features {
                rows: 10,
                chars: 200,
                input: 1000.,
                output: 200.,
                ms: 1600.,
            },
            actual: Actual {
                ms,
                input: 1000,
                output: 200,
                cached: Some(500),
            },
        }
    }

    #[test]
    fn holdout_never_learns_from_its_own_targets() {
        let a = vec![row(0, 1000); 16 + BLOCK * 2];
        let before = predict_blocks(&a, 16);
        let mut changed = a;
        for r in &mut changed[16..16 + BLOCK] {
            *r = row(0, 5000);
        }
        let after = predict_blocks(&changed, 16);
        assert_eq!(before[0], after[0]);
        assert_eq!(&before[1][..2], &after[1][..2]);
        assert!(before[1][2].ms < after[1][2].ms);
        assert_eq!(before[0][0].ms, 1600. * BLOCK as f64);
        let expected = (1000. * 2. + 200. * 8.) * BLOCK as f64 / 1e6;
        assert!((before[0][0].yuan - expected).abs() < 1e-9);
        assert!(before[0][1].yuan < before[0][0].yuan);
    }
    #[test]
    fn untrained_language_and_stage_have_no_warm_history() {
        let mut rows = vec![row(0, 1000); 20];
        rows.extend([row(1, 1500), row(2, 1500), row(3, 1500)]);
        let pred = predict_blocks(&rows, 20);
        assert_eq!(pred.len(), 1);
        assert_eq!(pred[0][0], pred[0][1]);
        assert_eq!(pred[0][0], pred[0][2]);
    }
}
