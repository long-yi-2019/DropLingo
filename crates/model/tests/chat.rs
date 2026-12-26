mod support;

use droplingo_core::{Entry, Kind, Translator};
use droplingo_model::OpenAiTranslator;
use serde_json::{json, Value};
use std::time::{Duration, Instant};
use support::{http, serve};

const TIMEOUT: Duration = Duration::from_secs(3);
const KEY: &str = "test-secret-token";

fn entries() -> [Entry; 2] {
    [
        Entry {
            source: "Hello, \"[name]\"!\n".into(),
            file: "C:\\Private\\game\\script.rpy".into(),
            line: 987,
            kind: Kind::Dialogue,
            speaker: Some("Alice".into()),
        },
        Entry {
            source: "はい".into(),
            file: "C:\\Private\\game\\menu.rpy".into(),
            line: 992,
            kind: Kind::Choice,
            speaker: None,
        },
    ]
}

fn completion(content: &str) -> String {
    http(
        200,
        &json!({
            "choices": [{
                "finish_reason": "stop",
                "message": {"role": "assistant", "content": content}
            }]
        })
        .to_string(),
    )
}

fn payload(request: &support::Request) -> Value {
    let wire = request.body.to_string();
    for secret in ["Private", "script.rpy", "menu.rpy", KEY] {
        assert!(!wire.contains(secret));
    }
    serde_json::from_str(request.body["messages"][1]["content"].as_str().unwrap()).unwrap()
}

#[test]
fn analysis_samples_cast_and_late_dialogue_and_reads_japanese_character_notes() {
    let mut sample = vec![entries()[0].clone(); 10000];
    sample[0].source = "a".repeat(50_000);
    sample[381].kind = Kind::Character;
    sample[381].source = "葵".into();
    sample[9999].source = "銀河鉄道の駅".into();
    let result = json!({
        "world":"银河铁道连接两个世界",
        "terms":[
            {"kind":"character","source":"葵","target":"小葵","note":"敬称，车长的后辈","alternatives":["阿葵"]},
            {"kind":"term","source":"銀河鉄道","target":"银河铁道","note":"专名","alternatives":[]}
        ]
    });
    let (answer, requests) = serve(&[completion(&result.to_string())], |base| {
        OpenAiTranslator::new(&base, "m", KEY, TIMEOUT)
            .unwrap()
            .analyze(&sample, &|| false)
    });
    let data = payload(&requests[0]);
    assert_eq!(data["task"], "analyze");
    assert!(data.to_string().len() < 32768);
    assert!(data.to_string().contains("葵"));
    assert!(data.to_string().contains("銀河鉄道の駅"));
    let (terms, world) = answer.unwrap();
    assert_eq!(world, "银河铁道连接两个世界");
    assert_eq!(terms[0].alternatives, ["阿葵"]);
    assert_eq!(terms[0].note, "敬称，车长的后辈");
    assert_eq!(terms[1].target, "银河铁道");
}

#[test]
fn analysis_keeps_only_grounded_valid_unique_terms_from_one_json_block() {
    let result = json!({"world":"教室", "terms":[
        {"kind":"term","source":"Hello","target":"您好 [new]"},
        {"kind":"term","source":"unknown","target":"佚名"},
        {"kind":"term","source":"Hello","target":"您好"},
        {"kind":"term","source":"Hello","target":"你好"}
    ]});
    for content in [result.to_string(), format!("```json\r\n{result}\r\n```")] {
        let (answer, _) = serve(&[completion(&content)], |base| {
            OpenAiTranslator::new(&base, "m", KEY, TIMEOUT)
                .unwrap()
                .analyze(&entries(), &|| false)
        });
        let (terms, world) = answer.unwrap();
        assert_eq!(terms.len(), 1);
        assert_eq!(terms[0].target, "您好");
        assert_eq!(world, "教室");
    }
    for content in [
        format!("explanation\n```json\n{result}\n```"),
        format!("```json\n{result}\n```\n{result}"),
        result.to_string().replace("unknown", KEY),
    ] {
        let (answer, _) = serve(&[completion(&content)], |base| {
            OpenAiTranslator::new(&base, "m", KEY, TIMEOUT)
                .unwrap()
                .analyze(&entries(), &|| false)
        });
        assert!(answer.is_err());
    }
}

#[test]
fn invalid_analysis_never_imports_invented_terms_controls_or_credentials() {
    for result in [
        json!({"world":KEY,"terms":[]}),
        json!({"world":"", "terms":[{"kind":"term","source":"Hello","target":"您好 [new]"}]}),
        json!({"world":"", "terms":[{"kind":"term","source":"unknown","target":"佚名"}]}),
        json!({"world":"", "terms":[{"kind":"term","source":"Hello","target":"您好","note":KEY}]}),
        json!({"world":"", "terms":[{"kind":"term","source":"Hello","target":"您好","alternatives":[KEY]}]}),
        json!({"world":"", "terms":[{"kind":"term","source":"Hello","target":""}]}),
        json!({"world":"", "terms":"private"}),
    ] {
        let (answer, _) = serve(&[completion(&result.to_string())], |base| {
            OpenAiTranslator::new(&base, "m", KEY, TIMEOUT)
                .unwrap()
                .analyze(&entries(), &|| false)
        });
        let error = answer.unwrap_err();
        assert!(!error.contains(KEY) && !error.contains("private"));
    }
}

#[test]
fn translation_and_review_keep_item_ids_order_and_validate_all_controls() {
    let context = json!({"style":"自然口语","terms":[{"source":"Alice","target":"爱丽丝"}]});
    let invalid = completion(r#"{"translations":[{"id":0,"text":"你好"},{"id":1,"text":"是"}]}"#);
    let ((), requests) = serve(&[success(), success(), invalid.clone(), invalid], |base| {
        let model = OpenAiTranslator::new(&base, "m", KEY, TIMEOUT).unwrap();
        let draft = model.contextual(&entries(), &context, &|| false).unwrap();
        assert!(draft[0].contains("[name]"));
        assert_eq!(
            model
                .review(&entries(), &context, &draft, &|| false)
                .unwrap(),
            draft
        );
        assert!(model.contextual(&entries(), &context, &|| false).is_err());
        assert!(model
            .review(&entries(), &context, &draft, &|| false)
            .is_err());
        assert!(model
            .review(&entries(), &context, &draft[..1], &|| false)
            .is_err());
        assert!(model.contextual(&entries(), &context, &|| true).is_err());
        assert!(model.analyze(&entries(), &|| true).is_err());
    });
    assert_eq!(requests.len(), 4);
    let translate = payload(&requests[0]);
    assert_eq!(translate["task"], "translate");
    assert_eq!(translate["context"], context);
    assert_eq!(translate["items"][0]["source"], entries()[0].source);
    let review = payload(&requests[1]);
    assert_eq!(review["task"], "review");
    assert!(review["items"][0]["draft"]
        .as_str()
        .unwrap()
        .contains("[name]"));
}

#[test]
fn oversized_drafts_and_pasted_secrets_are_refused_before_a_request() {
    let opt = droplingo_model::Options {
        budget: 512,
        review: true,
        ..Default::default()
    };
    let plan =
        droplingo_model::Plan::new(&entries(), &[Default::default(), Default::default()], &opt)
            .unwrap();
    let context = plan.context(&entries(), &[0, 1], &opt, &Default::default());
    let ((), requests) = serve(&[success()], |base| {
        let model = OpenAiTranslator::new(&base, "m", KEY, TIMEOUT).unwrap();
        let error = model
            .review(
                &entries(),
                &context,
                &[format!("{} [name]\n", "一".repeat(5000)), "是".to_owned()],
                &|| false,
            )
            .unwrap_err();
        assert!(error.contains("预算"));
        let error = model
            .contextual(&entries(), &json!({"prompt":KEY}), &|| false)
            .unwrap_err();
        assert!(!error.contains(KEY));
    });
    assert!(requests.is_empty());
}

fn success() -> String {
    completion(
        r#"{"translations":[{"id":1,"text":" 是 "},{"id":0,"text":"你好，\"[name]\"！\n"}]}"#,
    )
}

#[test]
fn sends_only_translation_context_and_restores_order_by_local_id() {
    let (result, requests) = serve(&[success()], |base| {
        OpenAiTranslator::new(&base, "local-model", KEY, TIMEOUT)
            .unwrap()
            .translate(&entries())
    });
    assert_eq!(result.unwrap(), ["你好，\"[name]\"！\n", " 是 "]);
    assert_eq!(requests.len(), 1);
    let request = &requests[0];
    assert!(request
        .headers
        .starts_with("POST /v1/chat/completions HTTP/1.1\r\n"));
    assert!(request
        .headers
        .to_ascii_lowercase()
        .contains("authorization: bearer test-secret-token\r\n"));
    let body = &request.body;
    assert!(!body.to_string().contains("Private"));
    assert!(!body.to_string().contains(KEY));
    assert_eq!(body["model"], "local-model");
    assert_eq!(body["messages"][0]["role"], "system");
    assert!(body["messages"][0]["content"]
        .as_str()
        .unwrap()
        .contains("简体中文"));
    assert_eq!(body["messages"][1]["role"], "user");
    let data: Value =
        serde_json::from_str(body["messages"][1]["content"].as_str().unwrap()).unwrap();
    assert_eq!(
        data,
        json!({"items": [
            {"id": 0, "kind": "Dialogue", "source": "Hello, \"[name]\"!\n", "speaker": "Alice"},
            {"id": 1, "kind": "Choice", "source": "はい"}
        ]})
    );
}

#[test]
fn accepts_full_endpoint_without_sending_an_empty_bearer_header() {
    let (result, requests) = serve(&[success()], |base| {
        OpenAiTranslator::new(&format!("{base}chat/completions/"), "m", "", TIMEOUT)
            .unwrap()
            .translate(&entries())
    });
    result.unwrap();
    assert_eq!(requests.len(), 1);
    assert!(requests[0]
        .headers
        .starts_with("POST /v1/chat/completions HTTP/1.1\r\n"));
    assert!(!requests[0]
        .headers
        .to_ascii_lowercase()
        .contains("authorization:"));
}

#[test]
fn cancellation_after_a_rate_limit_prevents_the_next_request() {
    let (result, requests) = serve(&[http(429, ""), success()], |base| {
        // Simulate a cancellation between the first attempt and any retry.
        let cancelled = std::cell::Cell::new(false);
        OpenAiTranslator::new(&base, "m", "", TIMEOUT)
            .unwrap()
            .translate_cancellable(&entries(), &|| cancelled.replace(true))
    });
    assert_eq!(requests.len(), 1);
    assert!(result.unwrap_err().contains("取消"));
}

#[test]
fn skips_network_for_empty_batches() {
    let (result, requests) = serve(&[], |base| {
        OpenAiTranslator::new(&base, "m", "", TIMEOUT)
            .unwrap()
            .translate(&[])
    });
    assert!(result.unwrap().is_empty());
    assert!(requests.is_empty());
}

fn failure(reply: String) -> String {
    let (result, requests) = serve(&[reply], |base| {
        OpenAiTranslator::new(&base, "m", KEY, TIMEOUT)
            .unwrap()
            .translate(&entries())
    });
    assert_eq!(requests.len(), 1);
    let err = result.unwrap_err();
    assert!(!err.contains("private") && !err.contains(KEY), "{err}");
    err
}

#[test]
fn strict_translation_reports_refusal_without_publishing_a_placeholder_or_private_reason() {
    let row = completion(
        r#"{"translations":[{"id":1,"refused":true},{"id":0,"text":"你好，[name]！\n"}]}"#,
    );
    let batch = http(
        200,
        r#"{"choices":[{"finish_reason":"content_filter","message":{"content":null}}]}"#,
    );
    for response in [row, batch] {
        assert!(failure(response.clone()).contains("拒绝"));
        let ((), requests) = serve(&[response.clone(), response.clone(), response], |base| {
            let model = OpenAiTranslator::new(&base, "m", KEY, TIMEOUT).unwrap();
            let ctx = json!({});
            let draft = ["你好，[name]！\n".into(), "是".into()];
            for result in [
                model.contextual(&entries(), &ctx, &|| false),
                model.partial_contextual(&entries(), &ctx, &|| false),
                model.review(&entries(), &ctx, &draft, &|| false),
            ] {
                assert!(result.unwrap_err().contains("拒绝"));
            }
        });
        assert_eq!(requests.len(), 3);
    }
}

#[test]
fn refusal_is_distinct_from_an_omission_and_preserves_other_lines_and_stage_order() {
    let mixed =
        completion(r#"{"translations":[{"id":1,"text":"我拒绝！"},{"id":0,"refused":true}]}"#);
    let missing = completion(r#"{"translations":[{"id":0,"refused":true}]}"#);
    let replies = [
        mixed.clone(),
        mixed.clone(),
        mixed,
        missing.clone(),
        missing,
    ];
    let ((), requests) = serve(&replies, |base| {
        let model = OpenAiTranslator::new(&base, "m", KEY, TIMEOUT).unwrap();
        let draft = ["你好，[name]！\n".into(), "是".into()];
        let send = |draft: Option<&[String]>, polish| {
            model.task_lines(&entries(), &json!({"polish":polish}), draft, &|| false)
        };
        for result in [
            send(None, false),
            send(Some(&draft), false),
            send(Some(&draft), true),
        ] {
            assert_eq!(result.unwrap(), [None, Some("我拒绝！".into())]);
        }
        assert_eq!(send(None, false).unwrap(), [None, Some(String::new())]);
        assert!(send(Some(&draft), false).is_err());
        assert!(send(Some(&draft[..1]), false).is_err());
    });
    assert_eq!(requests.len(), 5);
    assert_eq!(payload(&requests[1])["task"], "review");
    assert_eq!(payload(&requests[2])["task"], "polish");
}

#[test]
fn explicit_whole_batch_refusal_is_charged_once_and_never_retried() {
    use droplingo_model::usage::{Meter, Policy, Usage};
    let meter = Meter::new(Policy::default(), Usage::default(), |_| Ok(())).unwrap();
    let replies = [
        http(
            200,
            r#"{"choices":[{"finish_reason":"content_filter","message":{"content":"truncated"}}],"usage":{"prompt_tokens":50,"completion_tokens":1}}"#,
        ),
        http(
            200,
            r#"{"choices":[{"finish_reason":"stop","message":{"refusal":"private reason","content":null}}],"usage":{"prompt_tokens":10,"completion_tokens":3}}"#,
        ),
        http(
            400,
            r#"{"error":{"code":"content_filter","message":"private reason"},"usage":{"prompt_tokens":40,"completion_tokens":2}}"#,
        ),
        http(
            400,
            r#"{"error":{"code":"content_policy_violation","message":"private reason"}}"#,
        ),
    ];
    let ((), requests) = serve(&replies, |base| {
        let model = OpenAiTranslator::new(&base, "m", KEY, TIMEOUT)
            .unwrap()
            .with_meter(meter.clone());
        for _ in &replies {
            let result = model.task_lines(&entries(), &json!({}), None, &|| false);
            assert_eq!(result.unwrap(), [None, None]);
        }
    });
    let usage = meter.snapshot();
    assert_eq!((requests.len(), usage.requests, usage.retries), (4, 4, 0));
    assert_eq!((usage.input, usage.output, usage.unknown), (100, 6, 1));
}

#[test]
fn no_refusal_for_malformed_rows_broken_controls_secrets_or_other_service_errors() {
    for bad in [
        completion(r#"{"translations":[{"id":1,"refused":true,"text":"private"}]}"#),
        completion(r#"{"translations":[{"id":0,"refused":true,"reason":"private"}]}"#),
        completion(r#"{"translations":[{"id":0,"refused":true},{"id":0,"refused":true}]}"#),
        completion(r#"{"translations":[{"id":2,"refused":true}]}"#),
        completion(r#"{"translations":[{"id":1,"refused":"true"}]}"#),
        completion(
            r#"{"translations":[{"id":0,"refused":true},{"id":1,"text":"test-secret-token"}]}"#,
        ),
        completion(r#"{"translations":[{"id":0,"text":"你好"},{"id":1,"refused":true}]}"#),
        completion("I cannot translate this."),
        http(
            200,
            r#"{"choices":[{"finish_reason":"length","message":{"refusal":"private"}}]}"#,
        ),
        http(
            200,
            r#"{"choices":[{"finish_reason":"stop","message":{"refusal":"  "}}]}"#,
        ),
        http(401, r#"{"error":{"code":"content_filter"}}"#),
        http(400, r#"{"error":{"message":"private content_filter"}}"#),
        http(403, r#"{"error":{"code":"content_policy_violation"}}"#),
    ] {
        let (result, requests) = serve(&[bad], |base| {
            OpenAiTranslator::new(&base, "m", KEY, TIMEOUT)
                .unwrap()
                .task_lines(&entries(), &json!({}), None, &|| false)
        });
        let err = result.unwrap_err();
        assert_eq!(requests.len(), 1);
        assert!(!err.contains("private") && !err.contains(KEY), "{err}");
    }
}

#[test]
fn rejects_non_bijective_ids_or_blank_translations() {
    for translations in [
        json!([{"id":0,"text":"甲"}]),
        json!([{"id":0,"text":"甲"},{"id":1,"text":"乙"},{"id":2,"text":"丙"}]),
        json!([{"id":1,"text":"甲"},{"id":1,"text":"乙"}]),
        json!([{"id":0,"text":"甲"},{"id":2,"text":"乙"}]),
        json!([{"id":0,"text":"甲"},{"id":"1","text":"乙"}]),
        json!([{"id":0,"text":"甲"},{"id":1,"text":" \n　"}]),
        json!([{"id":0,"text":"甲"},{"id":1,"text":null}]),
    ] {
        failure(completion(
            &json!({"translations":translations}).to_string(),
        ));
    }
}

#[test]
fn rejects_malformed_or_truncated_responses_without_echoing_bodies() {
    for bad in [
        http(200, "private: invalid JSON"),
        http(200, r#"{"error":"private"}"#),
        completion("private: invalid JSON"),
        completion(r#"{"private":"not translations"}"#),
        success().replace("stop", "length"),
    ] {
        failure(bad);
    }
}

#[test]
fn refuses_redirects_and_non_transient_errors_without_leaking_the_body() {
    let redirect = "HTTP/1.1 307 Redirect\r\nLocation: /other\r\nContent-Length: 0\r\n\r\n";
    assert!(failure(redirect.into()).contains("307"));
    assert!(failure(http(401, "private: test-secret-token")).contains("401"));
}

#[test]
fn retries_rate_limit_and_service_error_with_the_same_payload() {
    let replies = [http(429, "busy"), http(503, "busy"), success()];
    let (result, requests) = serve(&replies, |base| {
        OpenAiTranslator::new(&base, "m", KEY, TIMEOUT)
            .unwrap()
            .translate(&entries())
    });
    assert_eq!(result.unwrap(), ["你好，\"[name]\"！\n", " 是 "]);
    assert_eq!(requests.len(), 3);
    assert_eq!(requests[0].body, requests[1].body);
    assert_eq!(requests[0].body, requests[2].body);
}

#[test]
fn respects_short_retry_after_delays() {
    let limited =
        "HTTP/1.1 429 Test\r\nRetry-After: 1\r\nConnection: close\r\nContent-Length: 0\r\n\r\n";
    let started = Instant::now();
    let (result, requests) = serve(&[limited.into(), success()], |base| {
        OpenAiTranslator::new(&base, "m", KEY, TIMEOUT)
            .unwrap()
            .translate(&entries())
    });
    result.unwrap();
    assert_eq!(requests.len(), 2);
    assert!(started.elapsed() >= Duration::from_secs(1));
}

#[test]
fn surfaces_long_retry_after_delays_without_replaying_early() {
    let delayed =
        "HTTP/1.1 503 Test\r\nRetry-After: 300\r\nConnection: close\r\nContent-Length: 0\r\n\r\n";
    let (result, requests) = serve(&[delayed.into(), success()], |base| {
        OpenAiTranslator::new(&base, "m", KEY, TIMEOUT)
            .unwrap()
            .translate(&entries())
    });
    assert_eq!(requests.len(), 1);
    assert!(result.unwrap_err().contains("503"));
}

#[test]
fn refuses_to_return_secrets_reflected_in_successful_translations() {
    let ordinary =
        completion(r#"{"translations":[{"id":0,"text":"第 1 个"},{"id":1,"text":"乙"}]}"#);
    let (result, _) = serve(&[ordinary], |base| {
        OpenAiTranslator::new(&base, "m", "1", TIMEOUT)
            .unwrap()
            .translate(&entries())
    });
    assert_eq!(result.unwrap(), ["第 1 个", "乙"]);
    failure(completion(
        r#"{"translations":[{"id":0,"text":"private: test-secret-token"},{"id":1,"text":"乙"}]}"#,
    ));
}

#[test]
fn reports_repeated_rate_limits_after_three_attempts() {
    let replies = vec![http(429, "private: test-secret-token"); 3];
    let (result, requests) = serve(&replies, |base| {
        OpenAiTranslator::new(&base, "m", KEY, TIMEOUT)
            .unwrap()
            .translate(&entries())
    });
    assert_eq!(requests.len(), 3);
    let err = result.unwrap_err();
    assert!(err.contains("429") && err.contains("限流"), "{err}");
    assert!(!err.contains("private") && !err.contains(KEY), "{err}");
}

#[test]
fn bounds_timeouts_before_headers_and_while_reading_body() {
    let partial = "HTTP/1.1 200 OK\r\nContent-Length: 200\r\n\r\nprivate";
    let replies = [String::new(), partial.into(), partial.into()];
    let (result, requests) = serve(&replies, |base| {
        OpenAiTranslator::new(&base, "m", KEY, Duration::from_millis(200))
            .unwrap()
            .translate(&entries())
    });
    assert_eq!(requests.len(), 3);
    let err = result.unwrap_err();
    assert!(err.contains("超时"), "{err}");
    assert!(!err.contains("private") && !err.contains(KEY), "{err}");
}

#[test]
fn limits_body_size_even_without_a_content_length() {
    let oversized = " ".repeat(1024 * 1024 + 1);
    let chunked = format!(
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{oversized}\r\n0\r\n\r\n",
        oversized.len()
    );
    assert!(failure(chunked).contains("过大"));
}

#[test]
fn permits_http_and_omitted_keys_only_on_loopback() {
    for base in [
        "http://localhost:11434/v1/",
        "http://127.0.0.2/v1",
        "http://[::1]/v1",
    ] {
        OpenAiTranslator::new(base, "local", "", TIMEOUT).unwrap();
    }
    OpenAiTranslator::new("https://api.example.org/v1", "m", KEY, TIMEOUT).unwrap();
    for (base, key) in [
        ("https://api.example.org/v1", " "),
        ("http://api.example.org/v1", KEY),
        ("http://localhost.example.org/v1", KEY),
        ("http://127.0.0.1.example.org/v1", KEY),
        ("http://[::]/v1", KEY),
        ("ftp://localhost/v1", KEY),
        ("api.example.org", KEY),
    ] {
        assert!(
            OpenAiTranslator::new(base, "m", key, TIMEOUT).is_err(),
            "{base}"
        );
    }
}

#[test]
fn rejects_bad_configuration_without_echoing_secrets() {
    let valid = "https://api.example.org/v1";
    for (base, model, key, timeout) in [
        ("https://user:private@example.org/v1", "m", KEY, TIMEOUT),
        ("https://api.example.org/v1?key=private", "m", KEY, TIMEOUT),
        ("https://api.example.org/v1#private", "m", KEY, TIMEOUT),
        (valid, "m", "private\r\nInjected: header", TIMEOUT),
        (valid, "  ", KEY, TIMEOUT),
        (valid, "m", KEY, Duration::ZERO),
    ] {
        let err = OpenAiTranslator::new(base, model, key, timeout)
            .err()
            .expect("invalid configuration accepted");
        assert!(!err.contains("private") && !err.contains(KEY), "{err}");
    }
}

#[test]
fn controlled_experiment_uses_production_prompts_but_hides_internal_options() {
    use droplingo_model::prompts::{self, Variant};
    let rows = entries();
    let context = json!({"mode":"fast","examples":true,"style":"自然流畅","prompt":"对话简练"});
    let (_, sent) = serve(&[success(), success()], |base| {
        let model = OpenAiTranslator::new(&base, "m", KEY, TIMEOUT).unwrap();
        model.contextual(&rows, &context, &|| false).unwrap();
        model
            .with_variant(Variant::A)
            .contextual(&rows, &context, &|| false)
            .unwrap();
    });
    assert_eq!(
        sent[0].body["messages"][0]["content"],
        prompts::translation(Variant::D, &rows, &context, false)
    );
    assert_ne!(sent[0].body["messages"][0], sent[1].body["messages"][0]);
    assert_eq!(payload(&sent[0]), payload(&sent[1]));
    assert_eq!(
        payload(&sent[0])["context"],
        json!({"style":"自然流畅","prompt":"对话简练"})
    );
    assert!(!sent[0].body["messages"][0]["content"]
        .as_str()
        .unwrap()
        .contains("对话简练"));
}

#[test]
fn lab_checks_before_network_limits_output_and_accounts_before_parsing_translation() {
    use droplingo_model::trial::Meter;
    use std::sync::{Arc, Mutex};
    #[derive(Default)]
    struct Ledger(Mutex<Vec<(u64, u64)>>);
    impl Meter for Ledger {
        fn reserve(&self, task: &str, bytes: usize, cap: u32) -> Result<u64, String> {
            assert_eq!(task, "translate");
            assert!(bytes > 100 && cap == 1024);
            if self.0.lock().unwrap().is_empty() {
                Ok(1)
            } else {
                Err("预算已用完".into())
            }
        }
        fn settle(&self, id: u64, input: u64, output: u64, _time: Duration) -> Result<(), String> {
            assert_eq!(id, 1);
            self.0.lock().unwrap().push((input, output));
            Ok(())
        }
        fn abandon(&self, _: u64) {
            panic!("a malformed translation with valid usage is already accounted for");
        }
    }
    let ledger = Arc::new(Ledger::default());
    let bad = http(
        200,
        &json!({"usage":{"prompt_tokens":345,"completion_tokens":63},
        "choices":[{"message":{"content":"not json"}}]})
        .to_string(),
    );
    let (_, sent) = serve(&[bad], |base| {
        let model = OpenAiTranslator::new(&base, "default", KEY, TIMEOUT)
            .unwrap()
            .with_trial("chosen", 1024, ledger.clone())
            .unwrap();
        assert!(model.contextual(&entries(), &json!({}), &|| false).is_err());
        assert!(model
            .contextual(&entries(), &json!({}), &|| false)
            .unwrap_err()
            .contains("预算"));
    });
    assert_eq!(*ledger.0.lock().unwrap(), [(345, 63)]);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].body["max_tokens"], 1024);
    assert_eq!(sent[0].body["model"], "chosen");
}

#[test]
fn cli_keeps_the_payload_while_receiving_default_language_guidance() {
    let (_, sent) = serve(&[success()], |base| {
        OpenAiTranslator::new(&base, "local", KEY, TIMEOUT)
            .unwrap()
            .translate(&entries())
            .unwrap()
    });
    let p = sent[0].body["messages"][0]["content"].as_str().unwrap();
    assert!(p.contains("俚语") && p.contains("敬语") && p.contains("自然流畅"));
    assert!(payload(&sent[0]).get("context").is_none());
}

#[test]
fn direct_generation_is_opt_in_for_compatible_models() {
    let (_, sent) = serve(&[success(), success()], |base| {
        let mut model = OpenAiTranslator::new(&base, "other", KEY, TIMEOUT).unwrap();
        model.translate(&entries()).unwrap();
        model.direct_generation(true).translate(&entries()).unwrap()
    });
    assert!(sent[0].body.get("thinking").is_none());
    assert_eq!(sent[1].body["thinking"], json!({"type":"disabled"}));
}
