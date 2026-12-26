mod support;
use droplingo_core::{Entry, Kind, Translator};
use droplingo_model::{
    trial,
    usage::{cached_tokens, Meter, Policy, Usage},
    OpenAiTranslator,
};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use support::{http, serve};

fn policy() -> Policy {
    Policy {
        input_price: 2.,
        cached_price: Some(0.2),
        output_price: 8.,
        ..Policy::default()
    }
}
fn response(usage: Value) -> String {
    http(200,&json!({"choices":[{"message":{"content":r#"{"translations":[{"id":0,"text":"你好"}]}"#}}],"usage":usage}).to_string())
}
fn client(url: &str, meter: &Meter) -> OpenAiTranslator {
    OpenAiTranslator::new(url, "offline", "example-key", Duration::from_secs(3))
        .unwrap()
        .with_meter(meter.clone())
}
fn send(model: &mut OpenAiTranslator) -> Result<Vec<String>, String> {
    model.translate(&[Entry {
        source: "Hello".into(),
        speaker: None,
        kind: Kind::Narration,
        file: "script.rpy".into(),
        line: 1,
    }])
}
fn meter(policy: Policy) -> Meter {
    Meter::new(policy, Usage::default(), |_| Ok(())).unwrap()
}
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-10, "{a} != {b}");
}

#[test]
fn observers_receive_only_numeric_attempts_and_retry_information() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let handle = log.clone();
    let m = meter(policy());
    serve(
        &[
            http(429, "{}"),
            response(
                json!({"prompt_tokens":99,"completion_tokens":11,"prompt_cache_hit_tokens":22}),
            ),
        ],
        |url| {
            let mut model = client(&url, &m).observe(move |a| handle.lock().unwrap().push(a));
            send(&mut model).unwrap();
        },
    );
    let seen = log.lock().unwrap();
    assert_eq!(seen.len(), 2);
    assert!(seen[0].throttled && !seen[0].success);
    let ok = seen[1];
    assert!(ok.retry && ok.success);
    assert_eq!((ok.work.rows, ok.work.chars), (1, 5));
    let actual = ok.actual.unwrap();
    assert_eq!(
        (actual.input, actual.output, actual.cached),
        (99, 11, Some(22))
    );
    assert_eq!(m.snapshot().requests, 2);
}
#[test]
fn calibration_attempt_limit_is_separate_from_game_totals() {
    let prior = Usage {
        requests: 200,
        input: 1_000_000,
        ..Usage::default()
    };
    let m = Meter::new(policy(), prior, |_| Ok(()))
        .unwrap()
        .with_calibration(30_000, 1)
        .unwrap();
    let (_, requests) = serve(
        &[
            response(json!({"prompt_tokens":55,"completion_tokens":6})),
            response(json!({})),
        ],
        |url| {
            let mut model = client(&url, &m);
            send(&mut model).unwrap();
            assert!(send(&mut model).unwrap_err().contains("试译"));
        },
    );
    assert_eq!(requests.len(), 1);
    assert_eq!(m.snapshot().requests, 201);
}
#[test]
fn calibration_token_reservation_blocks_before_dispatch() {
    let m = meter(policy()).with_calibration(4_096, 2).unwrap();
    let (_, requests) = serve(&[response(json!({}))], |url| {
        assert!(send(&mut client(&url, &m)).unwrap_err().contains("试译"));
    });
    assert!(requests.is_empty());
    assert_eq!(m.snapshot().requests, 0);
}
#[test]
fn stage_totals_cover_all_tasks_without_rebilling_or_reclassifying_history() {
    let old = serde_json::from_value(json!({
        "requests":3,"input":270,"output":30,"reportedInput":70,"cached":65,
        "unknown":1,"cost":0.012,"saved":0.001
    }))
    .unwrap();
    let m = Meter::new(policy(), old, |_| Ok(())).unwrap();
    let entries = [Entry {
        source: "Hello".into(),
        speaker: None,
        kind: Kind::Narration,
        file: "story.rpy".into(),
        line: 1,
    }];
    let (_, calls) = serve(
        &[
            http(
                200,
                &json!({"choices":[{"message":{"content":r#"{"world":"小镇","terms":[]}"#}}],
            "usage":{"prompt_tokens":100,"completion_tokens":5,"prompt_cache_hit_tokens":70}})
                .to_string(),
            ),
            response(
                json!({"prompt_tokens":200,"completion_tokens":8,"prompt_cache_hit_tokens":100}),
            ),
            response(json!({"prompt_tokens":100,"completion_tokens":2})),
            http(429, "{}"),
            response(
                json!({"prompt_tokens":300,"completion_tokens":2,"prompt_tokens_details":{"cached_tokens":30}}),
            ),
            response(
                json!({"prompt_tokens":400,"completion_tokens":11,"prompt_cache_hit_tokens":0}),
            ),
        ],
        |url| {
            let c = client(&url, &m);
            assert_eq!(c.cache_sample(), None);
            c.analyze(&entries, &|| false).unwrap();
            assert_eq!(c.cache_sample(), None);
            let draft = c.contextual(&entries, &json!({}), &|| false).unwrap();
            send(&mut c.clone()).unwrap();
            c.review(&entries, &json!({}), &draft, &|| false).unwrap();
            c.review(&entries, &json!({"polish":true}), &draft, &|| false)
                .unwrap();
            assert_eq!(c.cache_sample(), Some((200, 100)));
        },
    );
    assert_eq!(calls.len(), 6);
    let u = m.snapshot();
    let j = serde_json::to_value(&u).unwrap();
    let stages = &j["stages"];
    assert_eq!(stages["analyze"]["cached"], 70);
    assert_eq!(stages["translate"]["input"], 300);
    assert_eq!(stages["translate"]["reportedInput"], 200);
    assert_eq!(stages["translate"]["cached"], 100);
    assert_eq!(stages["review"]["requests"], 2);
    for key in ["retries", "throttled", "unknown"] {
        assert_eq!(stages["review"][key], 1);
        assert_eq!(stages["translate"][key], 0);
    }
    assert_eq!(stages["polish"]["reportedInput"], 400);
    assert_eq!(stages["polish"]["cached"], 0);
    assert_eq!(
        (
            u.requests,
            u.input,
            u.output,
            u.reported_input,
            u.cached,
            u.unknown
        ),
        (9, 1370, 58, 1070, 265, 2)
    );
    let sums = |k: &str| {
        stages
            .as_object()
            .unwrap()
            .values()
            .map(|s| s[k].as_f64().unwrap())
            .sum::<f64>()
    };
    approx(sums("requests"), 6.);
    approx(sums("pending"), 0.);
    approx(sums("elapsedMs"), u.elapsed_ms as f64);
    approx(sums("cost"), (900. * 2. + 200. * 0.2 + 28. * 8.) / 1e6);
    approx(sums("cost") + 0.012, u.cost);
    approx(sums("saved") + 0.001, u.saved);
    approx(
        stages["translate"]["saved"].as_f64().unwrap(),
        100. * 1.8 / 1e6,
    );
    assert_eq!(serde_json::from_value::<Usage>(j).unwrap(), u);
}

#[test]
fn parallel_translations_share_one_sample_and_one_reservation_per_request() {
    let m = meter(Policy {
        token_limit: 100_000,
        ..policy()
    });
    let replies = vec![
        response(json!({
            "prompt_tokens":100,"completion_tokens":2,"prompt_cache_hit_tokens":25
        }));
        4
    ];
    let (_, calls) = serve(&replies, |url| {
        let c = client(&url, &m);
        std::thread::scope(|workers| {
            for _ in 0..4 {
                workers.spawn(|| send(&mut c.clone()).unwrap());
            }
        });
        assert_eq!(c.cache_sample(), Some((400, 100)));
        // A new client that continues the ledger must start with a cold signal.
        assert_eq!(client(&url, &m).cache_sample(), None);
    });
    assert_eq!(calls.len(), 4);
    let u = m.snapshot();
    assert_eq!((u.requests, u.pending, u.reserved_tokens), (4, 0, 0));
    assert_eq!((u.input, u.output, u.cached), (400, 8, 100));
    let stage = &u.stages[&droplingo_model::usage::Stage::Translate];
    assert_eq!(
        (stage.requests, stage.pending, stage.reported_input),
        (4, 0, 400)
    );
    approx(stage.cost, u.cost);
    approx(stage.saved, u.saved);
}

#[test]
fn aliases_are_not_added_twice_and_unknown_cache_is_not_a_miss() {
    let m = meter(policy());
    let (_, calls) = serve(
        &[
            response(
                json!({"prompt_tokens":100,"completion_tokens":10,"prompt_cache_hit_tokens":60,"prompt_cache_miss_tokens":40,"prompt_tokens_details":{"cached_tokens":60}}),
            ),
            response(
                json!({"prompt_tokens":200,"completion_tokens":20,"prompt_tokens_details":{"cached_tokens":40}}),
            ),
            response(json!({"prompt_tokens":500,"completion_tokens":30})),
            response(
                json!({"prompt_tokens":50,"completion_tokens":10,"prompt_cache_hit_tokens":0}),
            ),
        ],
        |url| {
            let c = client(&url, &m);
            for _ in 0..4 {
                send(&mut c.clone()).unwrap();
            }
            assert_eq!(c.cache_sample(), Some((350, 100)));
            let u = c.meter().unwrap().snapshot();
            assert_eq!(
                (
                    u.requests,
                    u.input,
                    u.output,
                    u.cached,
                    u.reported_input,
                    u.unknown,
                    u.unpriced
                ),
                (4, 850, 70, 100, 350, 0, 0)
            );
            approx(u.cost, (750. * 2. + 100. * 0.2 + 70. * 8.) / 1e6);
            approx(u.saved, 100. * 1.8 / 1e6);
        },
    );
    assert!(calls
        .iter()
        .all(|r| r.body.get("max_tokens").is_none() && r.headers.contains("example-key")));
}
#[test]
fn bad_cache_reports_never_offer_a_discount() {
    for u in [
        json!({"prompt_tokens":5,"prompt_cache_hit_tokens":6}),
        json!({"prompt_tokens":5,"prompt_cache_hit_tokens":1,"prompt_cache_miss_tokens":2}),
        json!({"prompt_tokens":5,"prompt_cache_hit_tokens":1,"prompt_tokens_details":{"cached_tokens":5}}),
        json!({"prompt_tokens":5,"prompt_tokens_details":{"cached_tokens":-1}}),
    ] {
        assert_eq!(cached_tokens(&u), None);
    }
}
#[test]
fn malformed_completion_still_charged_and_cancellation_does_not_erase_usage() {
    let m = meter(Policy::default());
    let (_, calls) = serve(
        &[
            http(
                200,
                r#"{"usage":{"prompt_tokens":10,"completion_tokens":5}}"#,
            ),
            response(json!({"prompt_tokens":20,"completion_tokens":3})),
        ],
        |url| {
            let mut c = client(&url, &m);
            assert!(send(&mut c).is_err());
            assert!(c.assess(json!({})).is_err());
            let e = Entry {
                source: "Hi".into(),
                kind: Kind::Dialogue,
                file: "script.rpy".into(),
                line: 0,
                speaker: None,
            };
            let answer = c.translate_cancellable(&[e], &|| m.snapshot().requests >= 2);
            assert!(answer.unwrap_err().contains("取消"));
        },
    );
    assert_eq!(calls.len(), 2);
    let u = m.snapshot();
    assert_eq!(
        serde_json::to_value(&u).unwrap()["stages"]["translate"]["unpriced"],
        2
    );
    assert_eq!(
        (u.input, u.output, u.unknown, u.unpriced, u.unreserved),
        (30, 8, 0, 2, 0)
    );
}
#[test]
fn retries_count_429_and_preserve_unknown_usage() {
    let m = meter(Policy::default());
    let (_, calls) = serve(
        &[
            http(429, "{}"),
            response(json!({"prompt_tokens":10,"completion_tokens":3})),
        ],
        |url| {
            send(&mut client(&url, &m)).unwrap();
        },
    );
    assert_eq!(calls.len(), 2);
    let u = m.snapshot();
    assert_eq!(
        (
            u.requests,
            u.retries,
            u.throttled,
            u.unknown,
            u.unreserved,
            u.pending
        ),
        (2, 1, 1, 1, 1, 0)
    );
    assert!(Meter::new(
        Policy {
            token_limit: 100000,
            ..Policy::default()
        },
        u,
        |_| Ok(())
    )
    .is_err());
}
#[test]
fn checkpointed_reservation_survives_crash_and_releases_only_known_usage() {
    let writes = Arc::new(Mutex::new(vec![]));
    let log = Arc::clone(&writes);
    let p = Policy {
        token_limit: 100000,
        cost_limit: 1.,
        ..policy()
    };
    let m = Meter::new(p.clone(), Usage::default(), move |u| {
        log.lock().unwrap().push(u.clone());
        Ok(())
    })
    .unwrap();
    let (_, calls) = serve(
        &[
            response(
                json!({"prompt_tokens":100,"completion_tokens":50,"prompt_cache_hit_tokens":20}),
            ),
            response(Value::Null),
        ],
        |url| {
            let mut c = client(&url, &m);
            send(&mut c).unwrap();
            send(&mut c).unwrap();
        },
    );
    assert!(calls.iter().all(|r| r.body["max_tokens"] == 4096));
    let log = writes.lock().unwrap();
    assert_eq!(log.len(), 4);
    let pre = &log[0];
    assert_eq!(pre.pending, 1);
    assert_eq!(
        serde_json::to_value(pre).unwrap()["stages"]["translate"]["pending"],
        1
    );
    assert_eq!(
        pre.reserved_tokens,
        calls[0].body.to_string().len() as u64 + 512 + 4096
    );
    assert!(pre.reserved_cost > 0.);
    let crash = Meter::new(p, pre.clone(), |_| Ok(())).unwrap().snapshot();
    let recovered = &serde_json::to_value(&crash).unwrap()["stages"]["translate"];
    assert_eq!(recovered["pending"], 0);
    assert_eq!(recovered["unknown"], 1);
    assert_eq!(recovered["requests"], 1);
    assert_eq!(
        (crash.unknown, crash.pending, crash.reserved_tokens),
        (1, 0, pre.reserved_tokens)
    );
    assert_eq!(log[1].reserved_tokens, 0);
    approx(log[1].reserved_cost, 0.);
    assert_eq!(log[3].unknown, 1);
    assert_eq!(log[3].reserved_tokens, pre.reserved_tokens);
    approx(log[3].reserved_cost, pre.reserved_cost);
    assert_eq!(m.snapshot(), log[3]);
}
#[test]
fn invalid_rates_and_limits_are_rejected_before_dispatch() {
    for p in [
        Policy {
            cost_limit: 1.,
            ..Policy::default()
        },
        Policy {
            cost_limit: -1.,
            ..policy()
        },
        Policy {
            input_price: f64::NAN,
            ..policy()
        },
        Policy {
            cached_price: Some(-1.),
            ..policy()
        },
    ] {
        assert!(p.validate().is_err());
    }
    assert!(Policy {
        cached_price: Some(0.),
        ..policy()
    }
    .validate()
    .is_ok());
    let (_, calls) = serve(&[], |url| {
        for m in [
            meter(Policy {
                cost_limit: 0.000001,
                ..policy()
            }),
            meter(Policy {
                token_limit: 5,
                ..policy()
            }),
            Meter::new(policy(), Usage::default(), |_| Err("无法存储".into())).unwrap(),
        ] {
            assert!(send(&mut client(&url, &m)).is_err());
            assert_eq!(m.snapshot().requests, 0);
            assert_eq!(
                serde_json::to_value(m.snapshot()).unwrap()["stages"],
                json!({})
            );
        }
    });
    assert!(calls.is_empty());
    assert!(Meter::new(
        Policy {
            cost_limit: 10.,
            ..policy()
        },
        Usage {
            unpriced: 1,
            ..Usage::default()
        },
        |_| Ok(())
    )
    .is_err());
}
#[test]
fn overrun_is_saved_and_stops_further_requests() {
    let m = meter(Policy {
        token_limit: 200000,
        ..policy()
    });
    let (_, calls) = serve(
        &[response(
            json!({"prompt_tokens":1,"completion_tokens":5000}),
        )],
        |url| {
            let mut c = client(&url, &m);
            assert!(send(&mut c).is_err());
            assert!(send(&mut c).is_err());
        },
    );
    assert_eq!(calls.len(), 1);
    let u = m.snapshot();
    assert!(u.blocked);
    assert_eq!(u.output, 5000);
}

struct TrialMeter(Mutex<Vec<Option<u64>>>);
impl trial::Meter for TrialMeter {
    fn reserve(&self, _: &str, _: usize, _: u32) -> Result<u64, String> {
        Ok(7)
    }
    fn settle(&self, _: u64, _: u64, _: u64, _: Duration) -> Result<(), String> {
        panic!("unexpected")
    }
    fn settle_cached(
        &self,
        id: u64,
        input: u64,
        output: u64,
        _: Duration,
        cached: Option<u64>,
    ) -> Result<(), String> {
        assert_eq!((id, input, output), (7, 100, 2));
        self.0.lock().unwrap().push(cached);
        Ok(())
    }
    fn abandon(&self, _: u64) {
        panic!("unexpected abandonment");
    }
}
#[test]
fn trial_without_a_desktop_meter_reports_only_valid_translation_samples() {
    let t = Arc::new(TrialMeter(Mutex::new(vec![])));
    let (_, calls) = serve(
        &[
            response(json!({"prompt_tokens":100,"completion_tokens":2})),
            response(
                json!({"prompt_tokens":100,"completion_tokens":2,"prompt_cache_hit_tokens":140}),
            ),
            response(
                json!({"prompt_tokens":100,"completion_tokens":2,"prompt_cache_hit_tokens":0}),
            ),
            response(
                json!({"prompt_tokens":100,"completion_tokens":2,"prompt_tokens_details":{"cached_tokens":80}}),
            ),
        ],
        |url| {
            let c = OpenAiTranslator::new(&url, "offline", "example-key", Duration::from_secs(3))
                .unwrap()
                .with_trial("offline", 123, t.clone())
                .unwrap();
            assert!(c.meter().is_none());
            for expected in [None, None, Some((100, 0)), Some((200, 80))] {
                send(&mut c.clone()).unwrap();
                assert_eq!(c.cache_sample(), expected);
            }
        },
    );
    assert_eq!(calls.len(), 4);
    assert_eq!(
        t.0.lock().unwrap().as_slice(),
        [None, None, Some(0), Some(80)]
    );
}

#[test]
fn trial_cache_statistics_do_not_change_its_cap() {
    let t = Arc::new(TrialMeter(Mutex::new(vec![])));
    let m = meter(policy());
    let (_, calls) = serve(
        &[response(
            json!({"prompt_tokens":100,"completion_tokens":2,"prompt_cache_hit_tokens":50}),
        )],
        |url| {
            let mut c = client(&url, &m)
                .with_trial("offline", 123, t.clone())
                .unwrap();
            send(&mut c).unwrap();
            assert_eq!(c.cache_sample(), Some((100, 50)));
        },
    );
    assert_eq!(calls[0].body["max_tokens"], 123);
    assert_eq!(m.snapshot().cached, 50);
    assert_eq!(t.0.lock().unwrap().as_slice(), [Some(50)]);
}

#[test]
fn targeted_retry_accepts_missing_ids_not_invalid_or_duplicate_rows() {
    let rows = [
        json!([{"id":2,"text":"后面"},{"id":1,"text":"   "}]),
        json!([{"id":1,"text":""},{"id":1,"text":"重复"}]),
        json!([{"id":1,"text":false}]),
        json!([{"id":1}]),
        json!([{"id":0,"text":"丢掉了变量"}]),
        json!([{"id":3,"text":"越界"}]),
        json!([{"id":2,"text":"后面"}]),
    ];
    let replies = rows.map(|r| {
        http(
            200,
            &json!({"choices":[{"message":{"content":json!({"translations":r}).to_string()}}]})
                .to_string(),
        )
    });
    let (_, calls) = serve(&replies, |url| {
        let c = client(&url, &meter(Policy::default()));
        let entries = ["Hi [name]", "Middle", "Last"].map(|s| Entry {
            source: s.into(),
            kind: Kind::Dialogue,
            speaker: None,
            file: "story.rpy".into(),
            line: 1,
        });
        let run = || c.partial_contextual(&entries, &json!({}), &|| false);
        assert_eq!(run().unwrap(), ["", "", "后面"]);
        for _ in 0..5 {
            assert!(run().is_err());
        }
        assert!(c.contextual(&entries, &json!({}), &|| false).is_err());
    });
    assert_eq!(calls.len(), 7);
}

#[test]
fn numeric_retry_keeps_other_ids_and_strict_modes_reject_it() {
    let reply = http(
        200,
        &json!({"choices":[{"message":{"content":json!({
        "translations":[{"id":1,"text":"两张票"},{"id":0,"text":"到站了。"}]
    }).to_string()}}]})
        .to_string(),
    );
    serve(&[reply.clone(), reply.clone(), reply], |url| {
        let c = client(&url, &meter(Policy::default()));
        let entries = ["Arrived.", "2 tickets"].map(|s| Entry {
            source: s.into(),
            kind: Kind::Dialogue,
            speaker: None,
            file: "s.rpy".into(),
            line: 1,
        });
        let partial = c.partial_contextual(&entries, &json!({}), &|| false);
        assert!(c.contextual(&entries, &json!({}), &|| false).is_err());
        assert!(c
            .review(
                &entries,
                &json!({}),
                &["到站了。".into(), "2张票".into()],
                &|| false
            )
            .is_err());
        assert_eq!(partial.unwrap(), ["到站了。", ""]);
    });
}
