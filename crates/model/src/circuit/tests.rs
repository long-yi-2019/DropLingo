use super::*;
use crate::OpenAiTranslator;
use droplingo_core::{Entry, Kind, Translator};
use std::sync::atomic::{AtomicBool, Ordering};

#[path = "../../tests/support/mod.rs"]
mod support;

fn gate() -> Circuit {
    Circuit::new(3, Duration::from_millis(25))
}

#[test]
fn a_late_retry_after_can_extend_but_never_shorten_the_cooldown() {
    let c = Circuit::new(1, Duration::from_secs(30));
    let stale = c.enter(&|| false).unwrap();
    let late = c.enter(&|| false).unwrap();
    c.enter(&|| false).unwrap().report(Event::Failed).unwrap();
    stale.report(Event::Wait(Duration::from_secs(80))).unwrap();
    late.report(Event::Wait(Duration::from_secs(20))).unwrap();
    assert!(c.wait() > 70);
}

#[test]
fn permits_exclude_stale_replies_and_only_one_probe_can_enter() {
    let c = gate();
    let old = c.enter(&|| false).unwrap();
    for _ in 0..3 {
        c.enter(&|| false).unwrap().report(Event::Failed).unwrap();
    }
    assert_eq!(c.wait(), 1);
    old.report(Event::Good).unwrap();
    assert_eq!(c.wait(), 1);
    let probe = c.enter(&|| false).unwrap();
    let attempted = AtomicBool::new(false);
    let attempt = || attempted.swap(true, Ordering::SeqCst);
    assert!(c.enter(&attempt).is_err());
    probe.report(Event::Good).unwrap();
    assert_eq!(c.wait(), 0);
    c.enter(&|| false).unwrap().report(Event::Good).unwrap();
}

#[test]
fn mixed_failures_trigger_the_ten_call_window_and_unhealthy_probes_pause() {
    let c = Circuit::new(3, Duration::ZERO);
    for i in 0..10 {
        let p = c.enter(&|| false).unwrap();
        assert!(!p.probe);
        p.report(if i % 2 == 0 {
            Event::Failed
        } else {
            Event::Good
        })
        .unwrap();
    }
    let p = c.enter(&|| false).unwrap();
    assert!(p.probe);
    p.report(Event::Failed).unwrap();
    let p = c.enter(&|| false).unwrap();
    assert!(p.probe);
    assert!(p.report(Event::Failed).unwrap_err().contains("暂停"));
    assert!(c.enter(&|| false).is_err());
}

fn row() -> Entry {
    Entry {
        source: "Hello".into(),
        kind: Kind::Narration,
        speaker: None,
        file: "script.rpy".into(),
        line: 1,
    }
}

#[test]
fn transient_errors_replay_actual_request_after_cooldown() {
    let good = support::http(
        200,
        r#"{"choices":[{"message":{"content":"{\"translations\":[{\"id\":0,\"text\":\"你好\"}]}"}}]}"#,
    );
    let (_, calls) = support::serve(
        &[
            support::http(503, "{}"),
            support::http(429, "{}"),
            support::http(502, "{}"),
            good,
        ],
        |url| {
            let mut m = OpenAiTranslator::new(&url, "local", "", Duration::from_secs(2)).unwrap();
            m.circuit = Some(gate());
            assert_eq!(m.translate(&[row()]).unwrap(), ["你好"]);
        },
    );
    assert_eq!(calls.len(), 4);
    assert!(calls
        .iter()
        .all(|r| r.body == calls[0].body && r.headers.contains("POST")));
}

#[test]
fn full_invalid_batches_count_but_a_single_bad_row_does_not() {
    let bad = support::http(
        200,
        r#"{"choices":[{"message":{"content":"{\"translations\":[]}"}}]}"#,
    );
    let (_, calls) = support::serve(&vec![bad; 6], |url| {
        let m = OpenAiTranslator::new(&url, "local", "", Duration::from_secs(2))
            .unwrap()
            .with_circuit(3);
        let run = |rows: &[Entry]| {
            m.recoverable_lines(rows, &serde_json::json!({}), None, &|| false)
                .unwrap()
        };
        for _ in 0..3 {
            run(&[row()]);
        }
        assert_eq!(m.circuit_wait(), 0);
        for _ in 0..3 {
            run(&[row(), row()]);
        }
        assert!(m.circuit_wait() > 0);
    });
    assert_eq!(calls.len(), 6);
}

#[test]
fn failed_repair_probe_must_not_reset_the_circuit() {
    let bad = support::http(
        200,
        r#"{"choices":[{"message":{"content":"{\"translations\":[]}"}}]}"#,
    );
    let (_, calls) = support::serve(&vec![bad; 3], |url| {
        let mut m = OpenAiTranslator::new(&url, "local", "", Duration::from_secs(2)).unwrap();
        m.circuit = Some(Circuit::new(1, Duration::ZERO));
        let run = |repair| {
            m.recoverable_lines(
                &[row(), row()],
                &serde_json::json!({"repair": repair}),
                None,
                &|| false,
            )
        };
        run(false).unwrap();
        run(true).unwrap();
        assert!(run(true).unwrap_err().contains("暂停"));
    });
    assert_eq!(calls.len(), 3);
}
