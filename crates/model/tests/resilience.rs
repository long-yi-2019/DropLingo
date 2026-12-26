mod support;
use droplingo_core::{Entry, Kind, Translator};
use droplingo_model::{
    usage::{Meter, Policy, Usage, CALIBRATION_LIMIT, REPAIR_LIMIT},
    OpenAiTranslator,
};
use serde_json::json;
use std::time::{Duration, Instant};
use support::{http, serve};

fn reply() -> String {
    http(
        200,
        &json!({"choices":[{"message":{"content":r#"{"translations":[{"id":0,"text":"你好"}]}"#}}],
        "usage":{"prompt_tokens":57,"completion_tokens":13}})
        .to_string(),
    )
}
fn model(url: &str, meter: Meter) -> OpenAiTranslator {
    OpenAiTranslator::new(url, "offline", "", Duration::from_secs(4))
        .unwrap()
        .with_meter(meter)
        .with_circuit(3)
}
fn row() -> Entry {
    Entry {
        source: "Hello".into(),
        kind: Kind::Narration,
        speaker: None,
        file: "game.rpy".into(),
        line: 1,
    }
}
fn meter(initial: Usage, limit: u64) -> Meter {
    Meter::new(Policy::default(), initial, |_| Ok(()))
        .unwrap()
        .with_repair_limit(limit)
        .unwrap()
}

#[test]
fn exhausted_breaker_can_be_cancelled_before_any_probe() {
    let m = meter(Usage::default(), 10000);
    let start = Instant::now();
    let (_, calls) = serve(
        &[http(429, "{}"), http(502, "{}"), http(503, "{}"), reply()],
        |url| {
            let mut c = model(&url, m.clone());
            let view = c.clone();
            let result = c.translate_cancellable(&[row()], &|| {
                view.circuit_wait() > 10 || start.elapsed() > Duration::from_secs(4)
            });
            assert_eq!(result.unwrap_err(), droplingo_core::CANCELLED);
            assert!(view.circuit_wait() > 10);
        },
    );
    assert_eq!(calls.len(), 3);
    assert_eq!(m.snapshot().retries, 2);
    assert_eq!(m.snapshot().throttled, 1);
}

#[test]
fn structured_quota_exhaustion_is_not_a_rate_limit_retry() {
    let m = meter(Usage::default(), 10000);
    let exhausted = http(
        429,
        r#"{"error":{"code":"insufficient_quota","message":"echoed-secret"}}"#,
    );
    let (_, calls) = serve(&[exhausted, reply()], |url| {
        let mut c = model(&url, m.clone());
        let message = c.translate(&[row()]).unwrap_err();
        assert!(message.contains("额度") && !message.contains("echoed-secret"));
        assert_eq!(c.translate(&[row()]).unwrap_err(), message);
    });
    assert_eq!(calls.len(), 1);
    assert_eq!(m.snapshot().throttled, 0);
}

#[test]
fn hard_failures_stop_the_shared_client_before_another_dispatch() {
    for code in [401, 402, 403] {
        let (_, calls) = serve(&[http(code, "{}"), reply()], |url| {
            let mut c = model(&url, meter(Usage::default(), 10000));
            let mut clone = c.clone();
            let msg = c.translate(&[row()]).unwrap_err();
            assert!(msg.contains(&code.to_string()));
            assert_eq!(clone.translate(&[row()]).unwrap_err(), msg);
        });
        assert_eq!(calls.len(), 1);
    }
}

#[test]
fn repair_budget_survives_restart_and_never_counts_regular_calls_twice() {
    let m = meter(Usage::default(), 50000);
    let call = |c: &OpenAiTranslator| {
        c.recoverable_lines(
            &[row()],
            &json!({"repair":true,"protectControls":true}),
            None,
            &|| false,
        )
    };
    let (_, calls) = serve(&[reply(), reply(), reply()], |url| {
        call(&model(&url, m.clone())).unwrap();
        let saved = m.snapshot();
        assert_eq!(
            (saved.repair_requests, saved.repair_tokens, saved.requests),
            (1, 70, 1)
        );
        let restored = meter(
            serde_json::from_slice(&serde_json::to_vec(&saved).unwrap()).unwrap(),
            70,
        );
        let mut c = model(&url, restored.clone());
        assert_eq!(call(&c).unwrap_err(), REPAIR_LIMIT);
        assert_eq!(c.translate(&[row()]).unwrap(), ["你好"]);
        let after = restored.snapshot();
        assert_eq!(
            (
                after.input + after.output,
                after.repair_tokens,
                after.requests
            ),
            (140, 70, 2)
        );
    });
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].body["max_tokens"], 4096);
    assert!(calls[1].body["max_tokens"].is_null());
    assert!(calls[1].headers.contains("POST"));
}

#[test]
fn hard_and_trial_caps_precede_the_optional_repair_cap() {
    let m = meter(Usage::default(), 0)
        .with_calibration(100, 10)
        .unwrap();
    let game = Meter::new(
        Policy {
            token_limit: 100,
            ..Default::default()
        },
        Usage::default(),
        |_| Ok(()),
    )
    .unwrap()
    .with_repair_limit(0)
    .unwrap();
    let (_, calls) = serve(&[reply()], |url| {
        let call = |m| {
            model(&url, m)
                .recoverable_lines(&[row()], &json!({"repair":true}), None, &|| false)
                .unwrap_err()
        };
        assert_eq!(call(m), CALIBRATION_LIMIT);
        assert!(call(game).contains("预算"));
    });
    assert!(calls.is_empty());
}

#[test]
fn desktop_retry_after_is_shared_visible_and_cancellable() {
    let wait =
        "HTTP/1.1 429 Test\r\nRetry-After: 70\r\nConnection: close\r\nContent-Length: 0\r\n\r\n";
    let start = Instant::now();
    let (_, calls) = serve(&[wait.into(), reply()], |url| {
        let mut c = model(&url, meter(Usage::default(), 50000));
        let view = c.clone();
        let cancel = || view.circuit_wait() > 40 || start.elapsed() > Duration::from_secs(2);
        assert_eq!(
            c.translate_cancellable(&[row()], &cancel).unwrap_err(),
            droplingo_core::CANCELLED
        );
        assert!((67..=70).contains(&view.circuit_wait()));
    });
    assert_eq!(calls.len(), 1);
}

#[test]
fn unknown_repair_and_crash_reservations_both_block_a_second_repair() {
    let history = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let collected = history.clone();
    let client_meter = Meter::new(Policy::default(), Usage::default(), move |u| {
        collected.lock().unwrap().push(u.clone());
        Ok(())
    })
    .unwrap()
    .with_repair_limit(30000)
    .unwrap();
    let (_, calls) = serve(&[http(429, "{}"), reply()], |url| {
        let c = model(&url, client_meter.clone());
        c.recoverable_lines(&[row()], &json!({"repair":true}), None, &|| false)
            .unwrap();
    });
    assert_eq!(calls.len(), 2);
    let saved = history.lock().unwrap();
    let cap = saved[0].repair_tokens;
    assert_eq!(saved[0].pending, 1);
    assert_eq!(saved[1].unknown, 1);
    assert_eq!(saved[1].repair_tokens, cap);
    assert_eq!(saved[3].repair_requests, 2);
    assert_eq!(saved[3].repair_tokens, cap + 70);
    assert_eq!(saved[3].retries, 1);
    for u in &saved[..2] {
        let m = meter(u.clone(), cap);
        let (_, calls) = serve(&[reply()], |url| {
            let c = model(&url, m.clone());
            assert_eq!(
                c.recoverable_lines(&[row()], &json!({"repair":true}), None, &|| false)
                    .unwrap_err(),
                REPAIR_LIMIT
            );
        });
        assert!(calls.is_empty());
        assert_eq!(m.snapshot().unknown, 1);
    }
}
