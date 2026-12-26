use super::*;
use crate::jobs::tasks::{Calibration, Task};

fn limits(batches: usize) -> Calibration {
    Calibration {
        batches,
        requests: 20,
        tokens: 60000,
    }
}

fn sample(
    j: &Jobs,
    w: &Workspace,
    model: &dyn Brain,
    o: Options,
    batches: usize,
) -> Result<Task, String> {
    j.calibrate(w, model, o, limits(batches), |_| {})
}

#[test]
fn a_calibration_commits_only_selected_batches_and_resume_skips_them() {
    let (p, w, j, o) = setup("fast");
    let model = Fake::default();
    let task = sample(&j, &w, &model, o.clone(), 2).unwrap();
    assert!(!p.patch().exists() && !p.stage().exists());
    assert!(!task.installed && task.calibration);
    assert_eq!(task.done, 16);
    assert_eq!(task.total, 25);
    assert_eq!(model.batches.lock().unwrap().len(), 2);
    assert!(sample(&j, &w, &model, o.clone(), 1).is_err());
    drop(j);
    let j = Jobs::default();
    j.scan(&p.0).unwrap();
    let continued = j.run_task(&w, &model, o, true, |_| {}).unwrap();
    assert!(continued.installed && p.patch().exists());
    let sent = model.batches.lock().unwrap();
    assert_eq!(sent.iter().flatten().count(), 25);
    assert_eq!(
        sent.iter()
            .flatten()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        25
    );
}

#[test]
fn rare_control_batch_is_covered_but_its_forward_parent_must_run_first() {
    let (p, w, j, mut o) = setup("quality");
    let mut script=String::from("label ending:\n    \"Spoiler [guest]\"\n    return\nlabel start:\n    \"Spoiler prologue\"\n    jump ending\n");
    for i in 0..14 {
        script.push_str(&format!(
            "label free_{i}:\n    \"Spoiler {i}\"\n    return\n"
        ));
    }
    fs::write(p.script(), script).unwrap();
    j.scan(&p.0).unwrap();
    o.review = true;
    let model = Fake::default();
    let task = sample(&j, &w, &model, o, 2).unwrap();
    assert_eq!(task.done, 2);
    let sent = model.batches.lock().unwrap();
    assert_eq!(sent[0], ["Spoiler prologue"]);
    assert_eq!(sent[1], ["Spoiler [guest]"]);
    assert_eq!(model.reviews.load(SeqCst), 1);
}

#[test]
fn a_small_calibration_cannot_install_even_if_every_line_is_ready() {
    let (p, w, j, mut o) = setup("quality");
    o.polish = true;
    let model = Fake::default();
    let task = sample(&j, &w, &model, o.clone(), 8).unwrap();
    assert_eq!(task.done, task.total);
    assert!(!task.installed && !p.patch().exists());
    assert_eq!(model.reviews.load(SeqCst), 0);
    let continued = j.run_task(&w, &model, o, true, |_| {}).unwrap();
    assert!(continued.installed);
    assert!(model.reviews.load(SeqCst) > 0);
    assert_eq!(model.batches.lock().unwrap().len(), 4);
}

#[test]
fn full_trial_requires_consistency_after_restart_including_a_last_batch_pause() {
    for pause in [false, true] {
        let (p, w, j, o) = setup("expert");
        let model = Fake::default();
        j.prepare_expert(&w, o.clone(), Intent::Create).unwrap();
        let trial = j.calibrate(&w, &model, o.clone(), limits(8), |progress| {
            if pause && progress.done == progress.total {
                j.pause().unwrap();
            }
        });
        assert_eq!(trial.is_err(), pause);
        drop(j);
        let j = Jobs::default();
        j.scan(&p.0).unwrap();
        let task = j.tasks(&w).unwrap().pop().unwrap();
        assert_eq!(task.done, task.total);
        assert_eq!(
            (task.stage.as_str(), task.stage_done, task.stage_total),
            ("consistency", 0, 25)
        );
        assert!(!task.installed && !p.patch().exists());
        let paid = model.batches.lock().unwrap().len();
        let checked = j.run_task(&w, &model, o, true, |_| {}).unwrap();
        assert_eq!(checked.stage, "complete");
        assert_eq!(model.batches.lock().unwrap().len(), paid);
        assert!(!checked.installed && !p.patch().exists());
    }
}

#[test]
fn calibration_preserves_existing_expert_edits_and_rejects_existing_patch() {
    let (p, w, j, o) = setup("expert");
    let model = Fake::default();
    j.prepare_expert(&w, o.clone(), Intent::Create).unwrap();
    j.edit_row(&w, 0, "锁定 1".into(), true).unwrap();
    assert!(sample(&j, &w, &model, o, 1).is_err());
    assert!(model.batches.lock().unwrap().is_empty());
    assert_eq!(j.tasks(&w).unwrap()[0].done, 1);
    let fast = Options::default();
    j.run_task(&w, &model, fast, false, |_| {}).unwrap();
    let original = fs::read(p.patch()).unwrap();
    let quality = Options {
        mode: "quality".into(),
        ..Default::default()
    };
    assert!(sample(&j, &w, &model, quality, 1).is_err());
    assert_eq!(fs::read(p.patch()).unwrap(), original);
}

#[test]
fn sample_must_validate_its_budget_before_creating_a_task() {
    let (_p, w, j, o) = setup("fast");
    let model = Fake::default();
    for count in [0, 33] {
        assert!(sample(&j, &w, &model, o.clone(), count).is_err());
    }
    for invalid in [
        Calibration {
            tokens: 0,
            ..limits(1)
        },
        Calibration {
            tokens: 2_000_001,
            ..limits(1)
        },
        Calibration {
            requests: 0,
            ..limits(1)
        },
        Calibration {
            requests: 129,
            ..limits(1)
        },
    ] {
        assert!(j.calibrate(&w, &model, o.clone(), invalid, |_| {}).is_err());
    }
    assert!(j.tasks(&w).unwrap().is_empty());
    assert!(model.batches.lock().unwrap().is_empty());
}

#[test]
fn reaching_the_cap_before_review_keeps_the_paid_draft_across_restart() {
    use serde_json::json;
    use std::time::Duration;
    let (p, w, j, mut o) = setup("quality");
    fs::write(p.script(), "label start:\n    \"Hello [guest]!\"\n").unwrap();
    j.scan(&p.0).unwrap();
    o.review = true;
    let reply = json!({"translations":[{"id":0,"text":"你好 ⟦0⟧!"}]});
    let (url, worker) =
        super::engine::mock_service(json!({"message":{"content":reply.to_string()}}));
    let client =
        droplingo_model::OpenAiTranslator::new(&url, "demo", "", Duration::from_secs(3)).unwrap();
    let cap = Calibration {
        requests: 1,
        ..limits(2)
    };
    let result = j.calibrate(&w, &client, o.clone(), cap, |_| {});
    worker.join().unwrap();
    let calibration = result.unwrap();
    assert_eq!(calibration.usage.requests, 1);
    assert_eq!(calibration.done, 0);
    assert_eq!(
        calibration.warnings,
        [droplingo_model::usage::CALIBRATION_LIMIT]
    );
    assert!(!calibration.installed && !p.patch().exists());
    drop(j);
    let j = Jobs::default();
    j.scan(&p.0).unwrap();
    let model = Fake::default();
    j.run_task(&w, &model, o, true, |_| {}).unwrap();
    assert!(model.batches.lock().unwrap().is_empty());
    assert_eq!(model.reviews.load(SeqCst), 1);
    assert_eq!(
        Game::open(&p.0).unwrap().read_patch().unwrap().translations["Hello [guest]!"],
        "你好 [guest]!"
    );
}

#[test]
fn pause_a_calibration_commits_completed_batch_and_does_not_restart_trial() {
    let (p, w, j, o) = setup("fast");
    let model = Fake::default();
    let result = j.calibrate(&w, &model, o.clone(), limits(3), |progress| {
        if progress.done > 0 {
            j.pause().unwrap();
        }
    });
    assert!(result.is_err());
    assert_eq!(j.tasks(&w).unwrap()[0].done, 8);
    assert!(!p.patch().exists());
    drop(j);
    let j = Jobs::default();
    j.scan(&p.0).unwrap();
    assert!(sample(&j, &w, &model, o.clone(), 2).is_err());
    let task = j.run_task(&w, &model, o, true, |_| {}).unwrap();
    assert!(task.installed);
    assert_eq!(model.batches.lock().unwrap().iter().flatten().count(), 25);
}

#[test]
fn expert_calibration_can_only_use_the_prepared_configuration() {
    let (p, w, j, o) = setup("expert");
    j.prepare_expert(&w, o.clone(), Intent::Create).unwrap();
    let model = Fake::default();
    let different = Options {
        style: "轻小说风格".into(),
        ..o.clone()
    };
    assert!(sample(&j, &w, &model, different, 1).is_err());
    assert!(model.batches.lock().unwrap().is_empty());
    let task = sample(&j, &w, &model, o.clone(), 1).unwrap();
    assert_eq!(task.done, 8);
    assert!(!task.installed && !p.patch().exists());
    let final_task = j.run_task(&w, &model, o, true, |_| {}).unwrap();
    assert!(!final_task.installed && !p.patch().exists());
    assert_eq!(final_task.done, 25);
    assert_eq!(model.batches.lock().unwrap().iter().flatten().count(), 25);
}

#[test]
fn sample_reserves_rare_strata_then_fills_the_rest_proportionally() {
    let (p, w, j, o) = setup("fast");
    let mut script = String::new();
    for i in 0..30 {
        let marker = if i < 20 {
            "short"
        } else if i < 29 {
            "very long full sentence with more words"
        } else {
            "tag [guest]"
        };
        script.push_str(&format!(
            "label branch_{i}:\n    \"{marker} {i}\"\n    return\n"
        ));
    }
    fs::write(p.script(), script).unwrap();
    j.scan(&p.0).unwrap();
    let model = Fake::default();
    let task = sample(&j, &w, &model, o, 9).unwrap();
    assert_eq!(task.done, 9);
    let batches = model.batches.lock().unwrap();
    let count = |s: &str| batches.iter().filter(|b| b[0].starts_with(s)).count();
    assert_eq!((count("short"), count("very"), count("tag")), (5, 3, 1));
}

#[test]
fn independent_batches_from_one_stratum_span_the_game_instead_of_only_the_opening() {
    let (p, w, j, o) = setup("fast");
    let script = (0..48)
        .map(|i| format!("label branch_{i}:\n    \"Spoiler {i}\"\n    return\n"))
        .collect::<String>();
    fs::write(p.script(), script).unwrap();
    j.scan(&p.0).unwrap();
    let model = Fake::default();
    sample(&j, &w, &model, o, 6).unwrap();
    let batches = model.batches.lock().unwrap();
    assert!(batches.iter().any(|b| b[0] == "Spoiler 0"));
    assert!(batches.iter().any(|b| b[0]
        .strip_prefix("Spoiler ")
        .unwrap()
        .parse::<usize>()
        .unwrap()
        >= 36));
}

#[test]
#[ignore = "Large offline stratified scheduling regression. Set DROPLINGO_STRESS=300000 for the larger run."]
fn calibration_large_graph_honors_dependencies_and_samples_distant_batches() {
    use std::{fmt::Write, time::Instant};
    let (p, w, j, mut o) = setup("quality");
    let count = match std::env::var("DROPLINGO_STRESS").as_deref() {
        Ok("300000") => 300_000,
        _ => 100_000,
    };
    o.review = true;
    o.batch_size = 24;
    let mut script = String::new();
    for n in (0..count).step_by(8) {
        // Forward references must prevent the two-line ending from being
        // chosen before the six-line opening, including late in the script.
        writeln!(script,"label ending_{n}:\n    \"Spoiler {n} [guest]\"\n    \"Spoiler {}\"\n    return\nlabel branch_{n}:",n+1).unwrap();
        for i in n + 2..n + 8 {
            writeln!(script, "    \"Spoiler {i}\"").unwrap();
        }
        writeln!(script, "    jump ending_{n}").unwrap();
    }
    fs::write(p.script(), script).unwrap();
    let start = Instant::now();
    assert_eq!(j.scan(&p.0).unwrap().count, count);
    let scan = start.elapsed();
    let model = Fake::default();
    let task = sample(&j, &w, &model, o, 32).unwrap();
    let elapsed = start.elapsed();
    assert!(task.calibration && !task.installed && !p.patch().exists());
    let batches = model.batches.lock().unwrap();
    assert_eq!(batches.len(), 32);
    assert_eq!(task.done, batches.iter().flatten().count());
    let mut starts = std::collections::HashSet::new();
    let mut endings = 0;
    for ids in batches.iter() {
        let first = ids[0]
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse::<usize>()
            .unwrap();
        if first % 8 == 0 {
            assert_eq!(ids.len(), 2);
            assert!(starts.contains(&(first + 2)));
            endings += 1;
        } else {
            assert_eq!(ids.len(), 6);
            assert_eq!(first % 8, 2);
            assert!(starts.insert(first));
        }
    }
    assert!(endings > 0);
    assert!(starts.iter().any(|&i| i >= count * 3 / 4));
    assert_eq!(j.tasks(&w).unwrap()[0].done, task.done);
    println!("stratified lines={count} batches={} committed={} openings={} endings={endings} scan={scan:?} calibrate={:?}",batches.len(),task.done,starts.len(),elapsed-scan);
}
