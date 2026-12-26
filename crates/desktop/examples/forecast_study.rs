//! One operator-authorized local study or an isolated loopback mock.
//! Run via scripts/forecast_study.py. This example has no API key argument.
use droplingo_desktop::jobs::{
    tasks::{Calibration, Forecast, Options, Policy, TaskProgress, Workspace},
    Jobs,
};
use droplingo_model::OpenAiTranslator;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{self, Read},
    path::Path,
    time::Instant,
};

mod study_support;
use study_support::{check_manifest, route, IO, MODEL};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Study {
    model: String,
    sample: usize,
    script: String,
    tokens: u64,
    requests: u64,
    batches: usize,
    sample_tokens: u64,
    sample_requests: u64,
    port: Option<u16>,
    mock_id: Option<u64>,
    resume: bool,
}

fn limits(p: &Study, live: bool) -> Result<(), String> {
    let route = if live {
        p.port.is_none() && p.mock_id.is_none() && p.model == MODEL
    } else {
        p.port.is_some_and(|n| n > 0) && p.mock_id.is_some() && p.model == "loopback" && !p.resume
    };
    if !route
        || !(1..=12).contains(&p.batches)
        || !(10_000..p.tokens).contains(&p.sample_tokens)
        || !(1..p.requests).contains(&p.sample_requests)
        || p.tokens > 500_000
        || p.requests > 200
    {
        return Err("Invalid model, route or caps".into());
    }
    Ok(())
}

fn quote(f: &Forecast) -> f64 {
    (2. * f.input as f64 - 1.96 * f.cached.unwrap_or_default() as f64 + 8. * f.output as f64) / 1e6
}
struct Mark {
    name: &'static str,
    elapsed: f64,
    cost: f64,
    done: usize,
    forecast: Forecast,
}

fn milestones(done: usize, total: usize) -> Vec<(usize, &'static str)> {
    [(10, "10%"), (50, "50%"), (75, "75%"), (90, "90%")]
        .into_iter()
        .filter(|(pct, _)| done * 100 < pct * total)
        .collect()
}

impl Mark {
    // Keep forecasts observable even when a later batch stops the run.
    fn log(&self) {
        println!(
            "{}",
            json!({"phase":self.name,"done":self.done,"elapsed":self.elapsed,
            "cost":self.cost,"forecast":self.forecast,"expected_yuan":quote(&self.forecast)})
        );
    }
}

fn execute(
    p: &Study,
    j: &Jobs,
    w: &Workspace,
    client: &OpenAiTranslator,
    total: usize,
    old: Forecast,
) -> Result<Value, String> {
    let options = Options {
        mode: "quality".into(),
        review: true,
        concurrency: 2,
        // Preserve the V0.8.3 payloads. Its mock checks original sources.
        study_plain_first_pass: true,
        ..Default::default()
    };
    let previous = j.get_usage(w)?;
    if (previous.requests != 0) != p.resume
        || previous.pending != 0
        || previous.unknown != 0
        || previous.blocked
    {
        return Err("Missing or unsettled usage ledger".into());
    }
    let initial = j.forecast(w, options.clone(), p.resume, false)?;
    if initial.remaining == 0 || !initial.problem.is_empty() {
        return Err("No remaining workload".into());
    }
    if p.resume {
        println!("{}", json!({"baseline":old,"quote":quote(&old)}));
    }
    let start = Instant::now();
    let mut marks = vec![Mark {
        name: if p.resume { "resumed" } else { "fixed" },
        elapsed: 0.,
        cost: previous.cost,
        done: total - initial.remaining,
        forecast: if p.resume { initial } else { old },
    }];
    marks[0].log();
    let mut upcoming = milestones(marks[0].done, total).into_iter().peekable();
    let mut capture = |p: TaskProgress| {
        if p.stage != "translating" || p.done == 0 || p.done >= total || p.usage.pending != 0 {
            return;
        }
        let Some(forecast) = p.forecast else { return };
        while let Some((_, name)) = upcoming.next_if(|(pct, _)| p.done * 100 >= pct * total) {
            let mark = Mark {
                name,
                elapsed: start.elapsed().as_secs_f64(),
                cost: p.usage.cost,
                done: p.done,
                forecast: forecast.clone(),
            };
            mark.log();
            marks.push(mark);
        }
    };
    let mut sampled = None;
    if !p.resume {
        let cap = Calibration {
            batches: p.batches,
            tokens: p.sample_tokens,
            requests: p.sample_requests,
        };
        let task = j.calibrate(w, client, options.clone(), cap, &mut capture)?;
        let used = j.get_usage(w)?;
        if task.installed
            || task.done == 0
            || task.done >= total
            || used.requests > p.sample_requests
            || used.input + used.output > p.sample_tokens
            || used.pending + used.unknown > 0
        {
            return Err("Check calibration checkpoint before continuing".into());
        }
        let mark = Mark {
            name: "calibrated",
            done: task.done,
            elapsed: start.elapsed().as_secs_f64(),
            cost: used.cost,
            forecast: task.forecast.ok_or("No calibration forecast")?,
        };
        mark.log();
        sampled = Some(mark);
        println!(
            "{}",
            json!({"checkpoint":task.done,"requests":used.requests,"tokens":used.input+used.output})
        );
    }
    let task = j.run_task(w, client, options, true, capture)?;
    let elapsed = start.elapsed().as_secs_f64();
    let end = j.get_usage(w)?;
    if !task.installed
        || task.done != total
        || end.requests > p.requests
        || end.input + end.output > p.tokens
        || end.pending + end.unknown > 0
    {
        return Err("Incomplete study".into());
    }
    marks.extend(sampled);
    marks.sort_by(|a, b| a.elapsed.total_cmp(&b.elapsed));
    let checks:Vec<Value>=marks.into_iter().map(|m|{
        let seconds=elapsed-m.elapsed;
        let yuan=end.cost-m.cost;
        let forecast=quote(&m.forecast);
        let relative=|pred:f64,actual:f64|(actual>0.).then(||100.*(pred/actual-1.).abs());
        json!({"phase":m.name,"done":m.done,"remaining":m.forecast.remaining,
            "progress_pct":100.*m.done as f64/total as f64,"predicted":m.forecast,
            "expected_yuan":forecast,"remaining_yuan":yuan,"remaining_seconds":seconds,
            "seconds_error_pct":relative(m.forecast.seconds as f64,seconds),"yuan_error_pct":relative(forecast,yuan)})
    }).collect();
    Ok(
        json!({"study":"quality","occurrences":p.sample,"unique":total,"refused":task.refused,
        "flagged":task.flagged,"corrected":task.corrected,"seconds_this_run":elapsed,"usage":end,"checks":checks}),
    )
}

fn run() -> Result<(), String> {
    let live = match env::args().nth(1).as_deref() {
        Some("live") => true,
        Some("mock") => false,
        _ => return Err("Select mock or explicitly live".into()),
    };
    let p: Study =
        serde_json::from_reader(io::stdin().take(200_000)).map_err(|_| "Invalid study manifest")?;
    limits(&p, live)?;
    let hash = match p.sample {
        80 => "c4d703c6dab13ba34234e456dce337fceaa3bf6b47615866a36a43bff4bc2a08",
        160 => "801637e5ec58284199420973292648b16af395930f2817b12914dcf0128bac9c",
        320 => "ace31fef331de33a662a85f2c05dc32a1f51ea7c31c054af442bcc194c7c81f9",
        _ => return Err("Unknown fixture".into()),
    };
    if format!("{:x}", Sha256::digest(p.script.as_bytes())) != hash {
        return Err("Sample changed".into());
    }
    let (endpoint, client) = route(p.port)?;
    let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
    let base = target.join(
        p.mock_id
            .map_or_else(|| "v083-live".into(), |id| format!("v083-mock-{id}")),
    );
    let manifest = json!({"digest":hash,"model":p.model,"tokens":p.tokens,"requests":p.requests,
        "batches":p.batches,"sample_tokens":p.sample_tokens,"sample_requests":p.sample_requests,
        "endpoint_id":format!("{:x}",Sha256::digest(endpoint.as_bytes()))});
    check_manifest(&base, &manifest, p.resume)?;
    let lock = fs::File::open(base.join("limits.json")).map_err(|_| IO)?;
    lock.try_lock().map_err(|_| "Study already running")?;
    let game = base.join("copy/game");
    let script = game.join("script.rpy");
    if !p.resume {
        fs::create_dir_all(&game).map_err(|_| IO)?;
        fs::write(&script, &p.script).map_err(|_| IO)?;
    }
    if fs::read_to_string(script).map_err(|_| IO)? != p.script
        || fs::read_dir(&game).map_err(|_| IO)?.count() != 1
    {
        return Err("Source changed or study already finished".into());
    }
    let j = Jobs::default();
    let w = Workspace::new(base.clone(), &endpoint, &p.model)
        .with_attempt_limit(p.requests)
        .with_policy(Policy {
            token_limit: p.tokens,
            input_price: 2.,
            output_price: 8.,
            cached_price: Some(0.04),
            ..Default::default()
        });
    let info = j.scan(&game)?;
    if info.installed || info.compatibility.occurrences != p.sample {
        return Err("Unexpected sample scan".into());
    }
    // The study intentionally skips paid glossary analysis. Subtract that
    // stage from the archived V0.8.2 estimate for a like-for-like baseline.
    let estimate = &info.compatibility.estimates["quality"];
    if !estimate.problem.is_empty() {
        return Err("Cold preflight failed".into());
    }
    let n = info.analysis_calls as u64;
    let input = estimate.input - 1670 * n;
    let output = estimate.output - 365 * n;
    let requests = estimate.requests - n;
    let old = Forecast {
        input,
        output,
        tokens: input + output,
        requests,
        remaining: info.count,
        seconds: ((requests * 400 + output * 6) * 2).div_ceil(3000),
        ..Default::default()
    };
    match execute(&p, &j, &w, &client, info.count, old) {
        Ok(report) => {
            fs::write(base.join("result.json"), report.to_string()).map_err(|_| IO)?;
            println!("{report}");
            Ok(())
        }
        Err(reason) => {
            if let Ok(u) = j.get_usage(&w) {
                eprintln!(
                    "{}",
                    json!({"requests":u.requests,"tokens":u.input+u.output,
                   "reserved":u.reserved_tokens,"unknown":u.unknown,"pending":u.pending})
                );
            }
            Err(reason)
        }
    }
}

fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn setup() -> Study {
        Study {
            model: MODEL.into(),
            sample: 160,
            script: String::new(),
            tokens: 150_000,
            requests: 64,
            batches: 3,
            sample_tokens: 40_000,
            sample_requests: 8,
            port: None,
            mock_id: None,
            resume: false,
        }
    }
    #[test]
    fn resumed_study_skips_past_milestones_even_on_the_boundary() {
        assert_eq!(milestones(194, 294), [(75, "75%"), (90, "90%")]);
        assert_eq!(milestones(10, 100)[0], (50, "50%"));
        assert_eq!(milestones(0, 294)[0], (10, "10%"));
    }
    #[test]
    fn mock_and_live_limits_cannot_be_interchanged() {
        assert!(limits(&setup(), true).is_ok());
        assert!(limits(&setup(), false).is_err());
        assert!(limits(
            &Study {
                port: Some(9000),
                ..setup()
            },
            true
        )
        .is_err());
        assert!(limits(
            &Study {
                model: "another".into(),
                ..setup()
            },
            true
        )
        .is_err());
        assert!(limits(
            &Study {
                requests: 0,
                ..setup()
            },
            true
        )
        .is_err());
        assert!(limits(
            &Study {
                sample_tokens: 150_000,
                ..setup()
            },
            true
        )
        .is_err());
        assert!(limits(
            &Study {
                sample_requests: 65,
                ..setup()
            },
            true
        )
        .is_err());
    }
    #[test]
    fn reruns_require_the_same_authorization_and_explicit_resume() {
        let path = env::temp_dir().join(format!("study-test-{}", std::process::id()));
        let original = json!({"cap":64});
        assert!(check_manifest(&path, &original, true).is_err());
        check_manifest(&path, &original, false).unwrap();
        assert!(check_manifest(&path, &original, false).is_err());
        assert!(check_manifest(&path, &json!({"cap":65}), true).is_err());
        check_manifest(&path, &original, true).unwrap();
        fs::remove_file(path.join("limits.json")).unwrap();
        fs::remove_dir(path).unwrap();
    }
}
