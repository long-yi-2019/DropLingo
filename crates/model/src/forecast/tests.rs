use super::*;

fn features(rows: u64, chars: u64) -> Features {
    let input = 800. + 32. * rows as f64 + 0.25 * chars as f64;
    let output = 9. * rows as f64 + 0.2 * chars as f64;
    Features {
        rows,
        chars,
        input,
        output,
        ms: 400. + 6. * output,
    }
}

fn observed(f: Features) -> Actual {
    let input = 680 + 26 * f.rows + f.chars / 3;
    let output = 6 + 7 * f.rows + f.chars / 4;
    let hit = 300 + f.rows * 9;
    Actual {
        input,
        output,
        cached: Some(hit),
        ms: 580 + (input - hit) / 3 + hit / 12 + output * 3,
    }
}
fn close(value: f64, expected: f64, epsilon: f64) {
    assert!(
        (value - expected).abs() <= epsilon * expected,
        "{value} vs {expected}"
    );
}

#[test]
fn unseen_stage_keeps_the_baseline_without_claiming_a_cache_discount() {
    let f = features(6, 220);
    let p = Predictor::default().predict(f);
    assert_eq!(
        (p.input, p.output, p.ms, p.cached, p.samples),
        (f.input, f.output, f.ms, None, 0)
    );
    assert!(p.time_error > 0.25 && p.token_error > 0.2);
}

#[test]
fn holdout_tracks_linear_response_with_varying_batch_shapes() {
    let mut fit = Predictor::default();
    for i in 0..250 {
        let f = features(i * 17 % 24 + 1, 100 + (i * 79) % 1200);
        fit.observe(f, observed(f));
    }
    for row in [features(8, 515), features(16, 905), features(3, 160)] {
        let p = fit.predict(row);
        let truth = observed(row);
        close(p.input, truth.input as f64, 0.03);
        close(p.output, truth.output as f64, 0.03);
        close(p.ms, truth.ms as f64, 0.08);
        assert_eq!(p.samples, 250);
        assert!(p.time_error < 0.15 && p.token_error < 0.12);
    }
}

#[test]
fn cache_uses_input_weight_and_never_counts_an_unknown_report_as_a_miss() {
    let mut fit = Predictor::default();
    let f = features(6, 220);
    let a = observed(f);
    fit.observe(f, Actual { cached: None, ..a });
    assert!(fit.predict(f).cached.is_none());
    for i in 0..10 {
        let (input, hit) = if i % 2 == 0 { (200, 200) } else { (1800, 0) };
        fit.observe(
            f,
            Actual {
                input,
                cached: Some(hit),
                ..a
            },
        );
        fit.observe(f, Actual { cached: None, ..a });
        fit.observe(
            f,
            Actual {
                cached: Some(a.input + 1),
                ..a
            },
        );
    }
    let p = fit.predict(f);
    close(p.cached.unwrap() / p.input, 0.1, 0.08);
}

#[test]
fn repeated_rows_survive_round_trip_and_then_adapt_to_a_slower_server() {
    let f = features(9, 144);
    let a = observed(f);
    let mut fit = Predictor::default();
    for _ in 0..2000 {
        fit.observe(f, a);
    }
    let raw = serde_json::to_vec(&fit).unwrap();
    assert!(raw.len() < 6000);
    let mut restored: Predictor = serde_json::from_slice(&raw).unwrap();
    assert!(restored.valid());
    let p = restored.predict(f);
    assert_eq!(p.samples, 2000);
    close(p.ms, a.ms as f64, 0.03);
    close(p.ms, fit.predict(f).ms, 1e-8);
    restored.observe(f, Actual { ms: 120000, ..a });
    close(restored.predict(f).ms, p.ms, 0.1);
    for _ in 0..140 {
        restored.observe(f, Actual { ms: a.ms * 2, ..a });
    }
    close(restored.predict(f).ms, 2. * p.ms, 0.1);
}

#[test]
fn invalid_and_extreme_samples_do_not_poison_small_or_unrelated_predictions() {
    let mut fit = Predictor::default();
    let f = features(6, 220);
    let a = observed(f);
    fit.observe(f, Actual { ms: 0, ..a });
    fit.observe(f, Actual { input: 0, ..a });
    fit.observe(
        Features {
            input: f64::NAN,
            ..f
        },
        a,
    );
    assert_eq!(fit.predict(f).samples, 0);
    fit.observe(f, Actual { ms: 300000, ..a });
    assert!(fit.predict(f).ms < f.ms * 2.);
    for _ in 0..50 {
        fit.observe(f, a);
    }
    for f in [features(1, 1), features(24, 4096), Features::default()] {
        let p = fit.predict(f);
        assert!(p.input.is_finite() && p.input >= 0. && p.output.is_finite() && p.output >= 0.);
        assert!(p.ms.is_finite() && p.ms >= 0. && p.cached.is_none_or(|n| n <= p.input));
    }
}

#[test]
fn persisted_non_finite_or_invalid_state_is_rejected() {
    let mut fit = Predictor::default();
    assert!(fit.valid());
    fit.latency.0[0][0] = 0.;
    assert!(!fit.valid());
    let fit = Predictor {
        hits: 2.,
        reported: 1.,
        ..Default::default()
    };
    assert!(!fit.valid());
}

#[test]
fn forecast_uses_cache_independently_of_completion_length() {
    let f = features(6, 220);
    let mut slow = Predictor::default();
    let mut fast = Predictor::default();
    for i in 0..240 {
        let a = observed(f);
        let hit = if i % 2 == 0 { 0 } else { a.input };
        let a = Actual {
            cached: Some(hit),
            ms: 1600 - hit,
            ..a
        };
        slow.observe(f, a);
        fast.observe(f, a);
    }
    for _ in 0..80 {
        let a = observed(f);
        slow.observe(
            f,
            Actual {
                cached: Some(0),
                ms: 1600,
                ..a
            },
        );
        fast.observe(
            f,
            Actual {
                cached: Some(a.input),
                ms: 1600 - a.input,
                ..a
            },
        );
    }
    assert!(slow.predict(f).ms > fast.predict(f).ms * 1.8);
}
