mod support;
use droplingo_core::{Entry, Kind};
use droplingo_model::OpenAiTranslator;
use serde_json::{json, Value};
use std::time::Duration;
use support::{http, serve, Request};

fn rows(sources: &[&str]) -> Vec<Entry> {
    sources
        .iter()
        .map(|text| Entry {
            source: (*text).into(),
            kind: Kind::Dialogue,
            speaker: None,
            file: "private.rpy".into(),
            line: 999,
        })
        .collect()
}

fn response(rows: Value) -> String {
    let content = json!({"translations":rows}).to_string();
    http(
        200,
        &json!({"choices":[{"message":{"content":content}}]}).to_string(),
    )
}

fn client(base: &str) -> OpenAiTranslator {
    OpenAiTranslator::new(base, "local", "local-key", Duration::from_secs(3)).unwrap()
}

fn payload(request: &Request) -> Value {
    assert!(request.headers.contains("POST /v1/chat/completions"));
    serde_json::from_str(request.body["messages"][1]["content"].as_str().unwrap()).unwrap()
}

#[test]
fn masking_does_not_bypass_preflight_secret_checks() {
    let answer = response(json!([{"id":0,"text":"你好 ⟦0⟧"}]));
    let (out, calls) = serve(&[answer], |url| {
        client(&url).recoverable_lines(
            &rows(&["Hello [local-key]"]),
            &json!({"protectControls":true}),
            None,
            &|| false,
        )
    });
    assert!(calls.is_empty());
    let msg = out.unwrap_err();
    assert!(msg.contains("密钥") && !msg.contains("local-key"));
}

#[test]
fn protected_review_rejects_a_single_invalid_revision_but_keeps_the_rest() {
    let entries = rows(&["Save {w}", "Cost %d"]);
    let draft = ["保存 {w}".to_owned(), "费用 %d".to_owned()];
    let reply = response(json!([{"id":0,"text":"遗漏"},{"id":1,"text":"价格 ⟦1⟧"}]));
    let (out, calls) = serve(&[reply], |url| {
        client(&url).recoverable_lines(
            &entries,
            &json!({"protectControls":true}),
            Some(&draft),
            &|| false,
        )
    });
    assert_eq!(out.unwrap(), [Some("".into()), Some("价格 %d".into())]);
    assert_eq!(calls.len(), 1);
}

#[test]
fn damaged_rows_do_not_discard_valid_neighbors_or_explicit_refusals() {
    let entries = rows(&[
        "[name]!", "Go", "3 foxes", "{w} Here", "Stop", "Welcome", "Alert",
    ]);
    let output = response(json!([
        {"id":3,"text":"这里{w=1}"}, {"id":0,"text":"丢了变量"},
        {"id":1,"text":"走"}, {"id":2,"text":"三只狐狸"},
        {"id":5,"refused":true}, {"id":6,"text":false}
    ]));
    let (result, calls) = serve(&[output], |url| {
        client(&url).recoverable_lines(&entries, &json!({}), None, &|| false)
    });
    assert_eq!(
        result.unwrap(),
        [
            Some("".into()),
            Some("走".into()),
            Some("".into()),
            Some("".into()),
            Some("".into()),
            None,
            Some("".into())
        ]
    );
    assert_eq!(calls.len(), 1);
    assert_eq!(payload(&calls[0])["items"][0]["source"], "[name]!");
}

#[test]
fn protected_initial_review_and_polish_preserve_nested_controls_and_escapes() {
    let source = "Hi [bag[0].name!q]{w=1.2}{i}OK{/i}\n\t%(cost)03d[[{{%%\\";
    let translated = "你好 [bag[0].name!q]{w=1.2}{i}可{/i}\n\t%(cost)03d[[{{%%\\";
    let encoded = "你好 ⟦0⟧⟦1⟧⟦2⟧可⟦3⟧⟦4⟧⟦5⟧⟦6⟧⟦7⟧⟦8⟧⟦9⟧⟦10⟧";
    let entries = rows(&[source, "{size=-3}Next"]);
    let draft = vec![translated.to_owned(), "{size=-3}然后".to_owned()];
    let reply = response(json!([{"id":1,"text":"⟦11⟧然后"},{"id":0,"text":encoded}]));
    let (_, calls) = serve(&[reply.clone(), reply.clone(), reply], |url| {
        let m = client(&url);
        for i in 0..3 {
            let context =
                json!({"protectControls":true,"repair":true,"polish":i==2,"style":"客观"});
            assert_eq!(
                m.recoverable_lines(
                    &entries,
                    &context,
                    (i > 0).then_some(draft.as_slice()),
                    &|| false
                )
                .unwrap(),
                [Some(translated.into()), Some("{size=-3}然后".into())]
            );
        }
    });
    for (i, task) in ["translate", "review", "polish"].iter().enumerate() {
        let p = payload(&calls[i]);
        assert_eq!(p["task"], *task);
        assert_eq!(p["context"], json!({"polish":i==2,"style":"客观"}));
        assert_eq!(
            p["items"][0]["source"],
            encoded.replace("你好", "Hi").replace("可", "OK")
        );
        assert_eq!(p["items"][1]["source"], "⟦11⟧Next");
        if i > 0 {
            assert_eq!(p["items"][0]["draft"], encoded);
        }
        let prompt = calls[i].body["messages"][0]["content"].as_str().unwrap();
        assert!(prompt.contains("⟦") && prompt.contains("补译"));
        assert!(!prompt.contains("bag[0]"));
    }
}

#[test]
fn only_exact_markers_in_order_are_restorable() {
    let cases = [
        "⟦0⟧⟦0⟧错",
        "⟦1⟧⟦0⟧错",
        "⟦0⟧错",
        "⟦0⟧⟦1⟧⟦2⟧错",
        "⟦0⟧⟦1⟧错⟦",
        "⟦0⟧⟦1⟧错⟧",
        "⟦0⟧⟦1⟧错[extra]",
        "⟦0⟧⟦1⟧错42",
        "[x]{w}错",
        "⟦00⟧⟦1⟧错",
        "⟦2⟧⟦3⟧错",
    ];
    let entries = rows(&["[x]{w}Go", "[y]{w}Stay"]);
    let replies = cases.map(|s| response(json!([{"id":0,"text":s},{"id":1,"text":"⟦2⟧⟦3⟧留下"}])));
    let (_, calls) = serve(&replies, |url| {
        let m = client(&url);
        for case in cases {
            assert_eq!(
                m.recoverable_lines(&entries, &json!({"protectControls":true}), None, &|| false)
                    .unwrap(),
                [Some("".into()), Some("[y]{w}留下".into())],
                "{case}"
            );
        }
    });
    assert_eq!(calls.len(), cases.len());
}

#[test]
fn original_marker_delimiters_cannot_collide_with_placeholders() {
    let entries = rows(&["Show ⟦5⟧ {w} now"]);
    let answer = response(json!([{"id":0,"text":"显示 ⟦0⟧5⟦1⟧ ⟦2⟧ 现在"}]));
    let (out, calls) = serve(&[answer], |url| {
        client(&url).recoverable_lines(&entries, &json!({"protectControls":true}), None, &|| false)
    });
    assert_eq!(
        payload(&calls[0])["items"][0]["source"],
        "Show ⟦0⟧5⟦1⟧ ⟦2⟧ now"
    );
    assert_eq!(out.unwrap(), [Some("显示 ⟦5⟧ {w} 现在".into())]);
}

#[test]
fn malformed_groups_never_contribute_guessed_translations() {
    let replies = [
        json!([{"id":0,"text":"a"},{"id":0,"text":"b"}]),
        json!([{"id":2,"text":"a"}]),
        json!([{"id":"0","text":"a"}]),
        json!([{"id":0,"refused":true,"text":"a"}]),
    ]
    .map(response);
    let replies = [
        replies.as_slice(),
        &[
            http(200, "not json"),
            http(200, "{}"),
            http(200, r#"{"choices":[{"message":{"content":"oops"}}]}"#),
            http(
                200,
                r#"{"choices":[{"finish_reason":"length","message":{"content":"truncated"}}]}"#,
            ),
        ],
    ]
    .concat();
    let (_, requests) = serve(&replies, |url| {
        let m = client(&url);
        for _ in 0..replies.len() {
            assert_eq!(
                m.recoverable_lines(&rows(&["Hi", "Bye"]), &json!({}), None, &|| false)
                    .unwrap(),
                [Some("".into()), Some("".into())]
            );
        }
    });
    assert_eq!(requests.len(), replies.len());
}

#[test]
fn protocol_errors_never_retry_explicit_refusals_or_bypass_a_hard_stop() {
    let replies = [
        http(401, "not json"),
        response(json!([{"id":0,"text":"local-key"}])),
        http(200, r#"{"error":{"code":"bad_credentials"}}"#),
        http(400, r#"{"error":{"code":"content_filter"}}"#),
        response(json!([{"id":1,"refused":true},{"id":0,"text":"a"},{"id":0,"text":"b"}])),
    ];
    let (_, calls) = serve(&replies, |url| {
        let m = client(&url);
        let send = || m.recoverable_lines(&rows(&["A", "B"]), &json!({}), None, &|| false);
        for _ in 0..3 {
            assert!(send().is_err());
        }
        assert_eq!(send().unwrap(), [None, None]);
        assert_eq!(send().unwrap(), [Some("".into()), None]);
    });
    assert_eq!(calls.len(), replies.len());
}

#[test]
fn a_repair_that_cannot_fit_returns_a_safe_failure_without_a_request() {
    let (out, calls) = serve(&[], |url| {
        client(&url).recoverable_lines(
            &rows(&["Hi [p]"]),
            &json!({"repair":true,"protectControls":true,"budget":1}),
            None,
            &|| false,
        )
    });
    assert_eq!(out.unwrap(), [Some("".into())]);
    assert!(calls.is_empty());
}
#[test]
fn forecast_counts_a_paid_repair_as_an_additional_attempt() {
    use std::sync::{Arc, Mutex};
    let history = Arc::new(Mutex::new(Vec::new()));
    let recorder = history.clone();
    let answer = response(json!([{"id":0,"text":"你好 ⟦0⟧"}]));
    let (out, calls) = serve(&[answer], |url| {
        client(&url)
            .observe(move |event| recorder.lock().unwrap().push(event.retry))
            .recoverable_lines(
                &rows(&["Hello [who]"]),
                &json!({"repair":true,"protectControls":true}),
                None,
                &|| false,
            )
    });
    assert_eq!(calls.len(), 1);
    assert_eq!(out.unwrap(), [Some("你好 [who]".into())]);
    assert_eq!(*history.lock().unwrap(), [true]);
}
