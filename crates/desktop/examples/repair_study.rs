//! Operator-authorized V0.8.4 quality comparison. Default to loopback only.
use droplingo_desktop::jobs::{
    tasks::{Options, Policy, Usage, Workspace},
    Jobs,
};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{self, Read},
    path::Path,
    time::Instant,
};

const SMALL: &str = "ace31fef331de33a662a85f2c05dc32a1f51ea7c31c054af442bcc194c7c81f9";
const LARGE: &str = "6c3a361de570db8d6e03abcc8e2180b6d3cf7610effaea819625dcb633ae81ad";
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Study {
    group: String,
    model: String,
    script: String,
    tokens: u64,
    requests: u64,
    port: Option<u16>,
    mock_id: Option<u64>,
    resume: bool,
}

mod study_support;
use study_support::{check_manifest, route, IO, MODEL};

impl Study {
    fn validate(&self, live: bool, digest: &str) -> Result<(usize, usize), String> {
        let route = if live {
            self.port.is_none() && self.mock_id.is_none() && self.model == MODEL
        } else {
            self.port.is_some_and(|p| p > 0)
                && self.mock_id.is_some()
                && self.model == "loopback"
                && !self.resume
        };
        let (sha, counts, tokens, requests) = match self.group.as_str() {
            "plain" | "protected" => (SMALL, (320, 294), 150000, 90),
            "large" => (LARGE, (2000, 1893), 750000, 500),
            _ => return Err("Unknown comparison group".into()),
        };
        if digest != sha
            || !route
            || !(1..=tokens).contains(&self.tokens)
            || !(1..=requests).contains(&self.requests)
        {
            return Err("Unexpected sample, model, route or budget".into());
        }
        Ok(counts)
    }
    fn folder(&self) -> String {
        match self.mock_id {
            Some(id) => format!("v084-mock-{}-{id}", self.group),
            None => format!("v084-live-{}", self.group),
        }
    }
    fn ready(&self, previous: &Usage) -> Result<(), String> {
        if (previous.requests != 0) != self.resume
            || previous.unknown != 0
            || previous.pending != 0
            || previous.blocked
            || previous.reserved_tokens != 0
        {
            return Err("Missing or unsettled comparison ledger".into());
        }
        Ok(())
    }
}

fn run() -> Result<(), String> {
    let live = match env::args().nth(1).as_deref() {
        Some("mock") => false,
        Some("live") => true,
        _ => return Err("Use the study driver".into()),
    };
    let p: Study = serde_json::from_reader(io::stdin().take(2_000_000))
        .map_err(|_| "Invalid study settings")?;
    let digest = format!("{:x}", Sha256::digest(p.script.as_bytes()));
    let (count, unique) = p.validate(live, &digest)?;
    let (endpoint, client) = route(p.port)?;
    let base = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target")
        .join(p.folder());
    let manifest = json!({"digest":digest,"group":p.group,"model":p.model,"tokens":p.tokens,"requests":p.requests,
        "service":format!("{:x}",Sha256::digest(endpoint.as_bytes()))});
    check_manifest(&base, &manifest, p.resume)?;
    let lock = fs::File::open(base.join("limits.json")).map_err(|_| IO)?;
    lock.try_lock().map_err(|_| "Study already running")?;
    let game = base.join("copy/game");
    let script = game.join("script.rpy");
    if !p.resume {
        fs::create_dir_all(&game).map_err(|_| IO)?;
        fs::write(&script, &p.script).map_err(|_| IO)?;
    }
    if fs::read_to_string(&script).map_err(|_| IO)? != p.script
        || fs::read_dir(&game).map_err(|_| IO)?.count() != 1
        || base.join("result.json").exists()
    {
        return Err("Unexpected source or already completed study".into());
    }
    let jobs = Jobs::default();
    let info = jobs.scan(&game)?;
    if info.installed || info.count != unique || info.compatibility.occurrences != count {
        return Err(format!(
            "Unexpected sample counts: {} occurrences, {} unique",
            info.compatibility.occurrences, info.count
        ));
    }
    let workspace = Workspace::new(base.clone(), &endpoint, &p.model)
        .with_attempt_limit(p.requests)
        .with_policy(Policy {
            token_limit: p.tokens,
            input_price: 2.,
            cached_price: Some(0.04),
            output_price: 8.,
            ..Default::default()
        });
    p.ready(&jobs.get_usage(&workspace)?)?;
    let options = Options {
        mode: "quality".into(),
        review: true,
        concurrency: 2,
        study_plain_first_pass: p.group == "plain",
        ..Default::default()
    };
    let estimate = jobs.forecast(&workspace, options.clone(), p.resume, false)?;
    if estimate.remaining == 0 || !estimate.problem.is_empty() {
        return Err("Invalid remaining work".into());
    }
    println!(
        "{}",
        json!({"study":p.folder(),"estimated_calls":estimate.requests,"estimated_tokens":estimate.tokens,"remaining":estimate.remaining})
    );
    let mut bucket = 0;
    let mut max_queued = 0;
    let start = Instant::now();
    let result=jobs.run_task(&workspace,&client,options,p.resume,|step|{
        max_queued=max_queued.max(step.recovery.queued);
        if 10*step.done/unique > bucket {
            bucket=10*step.done/unique;
            println!("{}",json!({"done":step.done,"requests":step.usage.requests,"tokens":step.usage.input+step.usage.output,
                "seconds":start.elapsed().as_secs_f64(),"recovery":step.recovery}));
        }
    });
    let elapsed = start.elapsed().as_secs_f64();
    let usage = jobs.get_usage(&workspace)?;
    let tokens = usage.input + usage.output;
    let settled = usage.requests <= p.requests
        && tokens <= p.tokens
        && usage.pending == 0
        && usage.unknown == 0
        && !usage.blocked;
    if !settled || result.is_err() {
        eprintln!(
            "{}",
            json!({"requests":usage.requests,"tokens":tokens,"pending":usage.pending,"unknown":usage.unknown,
            "reserved":usage.reserved_tokens,"seconds":elapsed})
        );
    }
    let task = result?;
    if !settled || !task.installed || task.done != unique || task.recovery.queued != 0 {
        return Err("Unsettled or incomplete study".into());
    }
    let cache = (usage.reported_input > 0)
        .then(|| 100. * usage.cached as f64 / usage.reported_input as f64);
    let report = json!({
        "study":p.folder(),"group":p.group,"model":p.model,"occurrences":count,"unique":unique,
        "seconds_this_run":elapsed,"resumed":p.resume,"tokens":tokens,"cache_pct":cache,
        "repaired":task.recovery.repaired,"max_queued":max_queued,"unresolved":task.recovery.unresolved,
        "refused":task.refused.saturating_sub(task.recovery.unresolved),
        "corrected":task.corrected,"flagged":task.flagged,"usage":usage
    });
    fs::write(base.join("result.json"), report.to_string()).map_err(|_| IO)?;
    println!("{report}");
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pilot() -> Study {
        Study {
            group: "plain".into(),
            model: "deepseek-v4.1-flash-1214".into(),
            script: String::new(),
            tokens: 150000,
            requests: 90,
            port: None,
            mock_id: None,
            resume: false,
        }
    }

    #[test]
    fn small_and_large_caps_are_not_transferable() {
        let a = pilot();
        let b = Study {
            group: "protected".into(),
            ..pilot()
        };
        assert_eq!(a.validate(true, SMALL).unwrap(), (320, 294));
        assert_eq!(b.validate(true, SMALL).unwrap(), (320, 294));
        assert_ne!(a.folder(), b.folder());
        assert!(a.validate(true, LARGE).is_err());
        let mut large = Study {
            group: "large".into(),
            tokens: 750000,
            requests: 500,
            ..pilot()
        };
        assert_eq!(large.validate(true, LARGE).unwrap(), (2000, 1893));
        assert!(large.validate(true, SMALL).is_err());
        large.requests += 1;
        assert!(large.validate(true, LARGE).is_err());
        for invalid in [
            Study {
                group: "other".into(),
                ..pilot()
            },
            Study {
                model: "other".into(),
                ..pilot()
            },
            Study {
                tokens: 0,
                ..pilot()
            },
            Study {
                requests: 0,
                ..pilot()
            },
            Study {
                tokens: 150001,
                ..pilot()
            },
            Study {
                requests: 91,
                ..pilot()
            },
            Study {
                mock_id: Some(14),
                ..pilot()
            },
            Study {
                port: Some(8080),
                ..pilot()
            },
        ] {
            assert!(invalid.validate(true, SMALL).is_err());
        }
    }

    #[test]
    fn isolated_local_test_cannot_start_a_paid_run() {
        let mock = Study {
            model: "loopback".into(),
            port: Some(8080),
            mock_id: Some(1),
            ..pilot()
        };
        assert!(mock.validate(false, SMALL).is_ok());
        assert!(mock.validate(true, SMALL).is_err());
        assert!(pilot().validate(false, SMALL).is_err());
        assert_ne!(mock.folder(), pilot().folder());
        assert!(Study {
            resume: true,
            ..mock
        }
        .validate(false, SMALL)
        .is_err());
    }

    #[test]
    fn resume_requires_settled_requests_and_matching_usage() {
        let first = Usage {
            requests: 12,
            input: 3200,
            ..Usage::default()
        };
        assert!(pilot().ready(&first).is_err());
        let p = Study {
            resume: true,
            ..pilot()
        };
        assert!(p.ready(&Usage::default()).is_err());
        assert!(p.ready(&first).is_ok());
        assert!(p
            .ready(&Usage {
                pending: 1,
                ..first.clone()
            })
            .is_err());
        assert!(p
            .ready(&Usage {
                unknown: 1,
                ..first.clone()
            })
            .is_err());
        assert!(p
            .ready(&Usage {
                blocked: true,
                ..first
            })
            .is_err());
    }
}
