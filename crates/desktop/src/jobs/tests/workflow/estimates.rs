use super::*;

#[test]
fn cold_forecast_and_checkpoint_use_only_pending_real_batches() {
    let (p, w, j, o) = setup("fast");
    let cold = j.forecast(&w, o.clone(), false, false).unwrap();
    assert_eq!((cold.remaining, cold.requests, cold.samples), (25, 4, 0));
    assert_eq!(cold.cached, None);
    assert!(cold.time_error >= 0.2 && cold.token_error >= 0.2);
    assert!(!p.patch().exists());
    let mut live = Vec::new();
    let _ = j.run_task(&w, &Fake::default(), o.clone(), false, |p| {
        if let Some(f) = p.forecast {
            live.push((p.done, f.remaining));
        }
        if p.done >= 8 {
            j.pause().unwrap();
        }
    });
    assert!(live.contains(&(8, 17)));
    let f = j.forecast(&w, o.clone(), true, false).unwrap();
    assert_eq!((f.remaining, f.requests), (17, 3));
    assert!(f.tokens < cold.tokens);
    j.run_task(&w, &Fake::default(), o.clone(), true, |_| {})
        .unwrap();
    let done = j.forecast(&w, o, true, false).unwrap();
    assert_eq!(
        (done.remaining, done.requests, done.tokens, done.seconds),
        (0, 0, 0, 0)
    );
}

#[test]
fn plans_include_separate_analysis_review_and_polish() {
    let (_p, w, j, mut o) = setup("quality");
    o.review = true;
    let estimate = j.forecast(&w, o.clone(), false, false).unwrap();
    assert!(estimate.requests > 4);
    let first = j.forecast(&w, o.clone(), false, true).unwrap();
    assert_eq!(first.requests, estimate.requests + 1);
    assert!(first.tokens > estimate.tokens && first.seconds > estimate.seconds);
    o.polish = true;
    let polished = j.forecast(&w, o, false, false).unwrap();
    assert_eq!(polished.requests, estimate.requests + 4);
}

#[test]
fn study_attempt_ceiling_survives_reopen_and_a_fresh_calibration_cap() {
    use crate::jobs::tasks::{Calibration, Policy};
    use droplingo_model::OpenAiTranslator;
    let (p, _, j, mut o) = setup("fast");
    o.batch_size = 1;
    let (url, server) = super::engine::mock_service(
        serde_json::json!({"message":{"content":"{\"translations\":[{\"id\":0,\"text\":\"剧情 1\"}]}"}}),
    );
    let client = OpenAiTranslator::new(&url, "off", "", std::time::Duration::from_secs(4)).unwrap();
    let workspace = || {
        Workspace::new(p.0.join("user"), &url, "off")
            .with_policy(Policy::default())
            .with_attempt_limit(1)
    };
    let w = workspace();
    let trial = j
        .calibrate(
            &w,
            &client,
            o.clone(),
            Calibration {
                batches: 1,
                tokens: 50_000,
                requests: 10,
            },
            |_| {},
        )
        .unwrap();
    server.join().unwrap();
    let f = trial.forecast.unwrap();
    assert_eq!(
        (trial.done, f.requests, f.samples, f.current, f.remaining),
        (1, 24, 1, 1, 24)
    );
    drop(j);
    let j = Jobs::default();
    j.scan(&p.0).unwrap();
    let restored = j.forecast(&workspace(), o.clone(), true, false).unwrap();
    assert_eq!(
        (restored.samples, restored.current, restored.tokens),
        (1, 0, f.tokens)
    );
    assert!(j
        .run_task(&workspace(), &client, o.clone(), true, |_| {})
        .unwrap_err()
        .contains("预算"));
    assert_eq!(j.get_usage(&workspace()).unwrap().requests, 1);
    let other = Workspace::new(p.0.join("user"), &url, "other");
    assert_eq!(
        j.forecast(&other, o.clone(), false, false).unwrap().samples,
        0
    );
    fs::write(p.script(), "label start:\n    \"おはよう！\"\n").unwrap();
    j.scan(&p.0).unwrap();
    assert_eq!(
        j.forecast(&workspace(), o, false, false).unwrap().samples,
        0
    );
}
#[test]
fn known_analysis_cache_needs_no_extra_model_call_in_estimate() {
    let (p, w, j, o) = setup("quality");
    let base = j.forecast(&w, o.clone(), false, false).unwrap();
    let (url, server) = super::engine::mock_service(
        serde_json::json!({"message":{"content":"{\"terms\":[],\"world\":\"小镇\"}"}}),
    );
    let client =
        droplingo_model::OpenAiTranslator::new(&url, "demo", "", std::time::Duration::from_secs(4))
            .unwrap();
    j.analyze_with_cache(Some(&w), &client, false).unwrap();
    server.join().unwrap();
    let estimate = j.forecast(&w, o, false, true).unwrap();
    assert_eq!(base.requests, estimate.requests);
    assert!(!p.patch().exists());
}
