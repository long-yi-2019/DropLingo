use super::*;

#[test]
fn exact_context_replay_survives_reopen_force_refresh_and_clear() {
    let (p, w, j, mut o) = setup("quality");
    o.review = true;
    o.polish = true;
    let model = Fake::default();
    let first = j.run_task(&w, &model, o.clone(), false, |_| {}).unwrap();
    assert!(first.installed);
    let sent = model.batches.lock().unwrap().len();
    let checked = model.reviews.load(SeqCst);
    assert!(sent > 0 && checked > 0);
    drop(j);
    let j = Jobs::default();
    j.scan(&p.0).unwrap();
    let mut progress = Vec::new();
    let replay = j
        .run_task(&w, &model, o.clone(), false, |p| {
            progress.push(serde_json::to_value(p).unwrap())
        })
        .unwrap();
    assert_eq!(
        model.batches.lock().unwrap().len(),
        sent,
        "paid a second time"
    );
    assert_eq!(model.reviews.load(SeqCst), checked);
    assert_eq!(
        serde_json::to_value(&replay).unwrap()["reused"],
        replay.done
    );
    assert!(progress.iter().any(|v| v["reused"] == replay.done));
    o.style = "忠于原文".into();
    j.run_task(&w, &model, o.clone(), false, |_| {}).unwrap();
    assert!(model.batches.lock().unwrap().len() > sent);
    let other = Workspace::new(p.0.join("user"), "http://127.0.0.1:9000", "new");
    model.batches.lock().unwrap().clear();
    j.run_task(&other, &model, o.clone(), false, |_| {})
        .unwrap();
    assert!(!model.batches.lock().unwrap().is_empty());
    let mut force = serde_json::to_value(&o).unwrap();
    force["reuse"] = false.into();
    model.batches.lock().unwrap().clear();
    j.run_task(
        &other,
        &model,
        serde_json::from_value(force).unwrap(),
        false,
        |_| {},
    )
    .unwrap();
    assert!(!model.batches.lock().unwrap().is_empty());
    j.clear_task(&other, "quality").unwrap();
    model.batches.lock().unwrap().clear();
    j.run_task(&other, &model, o, false, |_| {}).unwrap();
    assert!(!model.batches.lock().unwrap().is_empty());
}

struct Hole(Mutex<Vec<Vec<String>>>);
impl Brain for Hole {
    fn translate(
        &self,
        items: &[Entry],
        _: &Value,
        _: &dyn Fn() -> bool,
    ) -> Result<Vec<String>, String> {
        let mut seen = self.0.lock().unwrap();
        seen.push(items.iter().map(|i| i.source.clone()).collect());
        Ok(items
            .iter()
            .map(|i| {
                if seen.len() == 1 && i.source == "Two" {
                    String::new()
                } else {
                    format!("译{}", i.source)
                }
            })
            .collect())
    }
    fn review(
        &self,
        _: &[Entry],
        _: &Value,
        _: &[String],
        _: &dyn Fn() -> bool,
    ) -> Result<Vec<String>, String> {
        unreachable!()
    }
}
#[test]
fn retry_just_the_missing_row_without_charging_for_valid_siblings() {
    let (p, w, j, o) = setup("fast");
    fs::write(
        p.script(),
        "label start:\n    \"One\"\n    \"Two\"\n    \"Three\"\n",
    )
    .unwrap();
    j.scan(&p.0).unwrap();
    let model = Hole(Mutex::default());
    j.run_task(&w, &model, o, false, |_| {}).unwrap();
    assert_eq!(
        *model.0.lock().unwrap(),
        [vec!["One", "Two", "Three"], vec!["Two"]]
    );
}

#[test]
fn persistent_game_usage_is_shared_but_not_part_of_the_translation_cache() {
    let (p, w, j, o) = setup("fast");
    j.run_task(&w, &Fake::default(), o, false, |_| {}).unwrap();
    let conn = workspace_db(&p);
    conn.execute(
        "INSERT OR REPLACE INTO game_usage(id,details) VALUES(1,?)",
        [r#"{"input":100,"cached":75,"reportedInput":100,"requests":1}"#],
    )
    .unwrap();
    let persisted = serde_json::to_value(j.tasks(&w).unwrap()).unwrap();
    assert_eq!(persisted[0]["usage"]["cached"], 75);
    j.clear_task(&w, "fast").unwrap();
    let expert = Options {
        mode: "expert".into(),
        ..Default::default()
    };
    let next = j.prepare_expert(&w, expert, Intent::Create).unwrap();
    assert_eq!(serde_json::to_value(next).unwrap()["usage"]["requests"], 1);
}

#[test]
fn memory_survives_reopen_and_corrections_are_not_dropped_by_manual_edit() {
    let (p, w, j, mut o) = setup("expert");
    fs::write(
        p.script(),
        "label start:\n    \"Nina is my sister.\"\n    \"Long ago.\"\n    \"Nina, wait.\"\n",
    )
    .unwrap();
    j.scan(&p.0).unwrap();
    o.memory_notes.push(droplingo_model::MemoryNote {
        id: 0,
        text: "妮娜是主角的姐姐".into(),
    });
    j.prepare_expert(&w, o.clone(), Intent::Create).unwrap();
    drop(j);
    let db = workspace_db(&p);
    let persisted: String = db
        .query_row(
            "SELECT text FROM story_memory WHERE mode='expert' AND id=0",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(persisted, "妮娜是主角的姐姐");
    let j = Jobs::default();
    j.scan(&p.0).unwrap();
    j.edit_row(&w, 1, "很久以前。".into(), true).unwrap();
    o.memory_notes[0].text = "妮娜是主角的妹妹".into();
    j.save_options(&w, o).unwrap();
    let persisted: String = db
        .query_row(
            "SELECT text FROM story_memory WHERE mode='expert' AND id=0",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(persisted, "妮娜是主角的妹妹");
}

#[test]
fn concurrent_scheduler_honors_forward_script_dependencies_and_warms_once() {
    let (p, w, j, mut o) = setup("quality");
    fs::write(
        p.script(),
        r#"label finale:
    "The door opened."
    return
label start:
    "She turned the key."
    jump finale
label free:
    "Clouds."
    return
"#,
    )
    .unwrap();
    j.scan(&p.0).unwrap();
    o.concurrency = 4;
    let fake = Fake::default();
    j.run_task(&w, &fake, o, false, |_| {}).unwrap();
    let sent = fake.batches.lock().unwrap();
    let start = sent
        .iter()
        .position(|b| b[0] == "She turned the key.")
        .unwrap();
    let end = sent
        .iter()
        .position(|b| b[0] == "The door opened.")
        .unwrap();
    assert!(
        start < end,
        "the dependent scene lost its predecessor: {sent:?}"
    );
}

#[test]
fn meter_is_exclusive_and_clearing_usage_keeps_the_translation_task() {
    let (p, w, j, o) = setup("fast");
    let _ = j.run_task(&w, &Fake::default(), o, false, |_| {}).unwrap();
    let store = crate::store::Store::open(&p.0.join("user"), &p.0.join("game"), "fast").unwrap();
    let live = store.meter(Default::default()).unwrap();
    assert!(j.reset_usage(&w, &Default::default()).is_err());
    drop(live);
    j.reset_usage(&w, &Default::default()).unwrap();
    assert_eq!(j.get_usage(&w).unwrap().requests, 0);
    assert_eq!(j.tasks(&w).unwrap()[0].done, 25);
}

#[test]
fn warmup_seeds_one_request_then_parallelizes_independent_paths() {
    let (p, w, j, mut o) = setup("fast");
    fs::write(p.script(),"label A:\n    \"First\"\n    return\nlabel B:\n    \"Second\"\n    return\nlabel C:\n    \"Third\"\n    return\n").unwrap();
    j.scan(&p.0).unwrap();
    struct Probe(std::thread::ThreadId, Mutex<Vec<bool>>);
    impl Brain for Probe {
        fn translate(
            &self,
            b: &[Entry],
            _: &Value,
            _: &dyn Fn() -> bool,
        ) -> Result<Vec<String>, String> {
            self.1
                .lock()
                .unwrap()
                .push(std::thread::current().id() == self.0);
            Ok(b.iter().map(|e| e.source.clone()).collect())
        }
        fn review(
            &self,
            _: &[Entry],
            _: &Value,
            _: &[String],
            _: &dyn Fn() -> bool,
        ) -> Result<Vec<String>, String> {
            unreachable!()
        }
    }
    o.concurrency = 3;
    let model = Probe(std::thread::current().id(), Mutex::default());
    j.run_task(&w, &model, o, false, |_| {}).unwrap();
    assert_eq!(*model.1.lock().unwrap(), vec![true, false, false]);
}

#[test]
fn interrupted_expert_force_refresh_never_resurrects_old_results() {
    let (p, w, j, o) = setup("expert");
    fs::write(
        p.script(),
        "label a:\n    \"First\"\n    return\nlabel b:\n    \"Second\"\n    return\n",
    )
    .unwrap();
    j.scan(&p.0).unwrap();
    let fake = Fake::default();
    j.run_task(&w, &fake, o.clone(), false, |_| {}).unwrap();
    fake.batches.lock().unwrap().clear();
    assert!(j
        .run_task(&w, &fake, o.clone(), false, |ev| {
            if ev.done == 1 {
                j.pause().unwrap();
            }
        })
        .is_err());
    drop(j);
    let j = Jobs::default();
    j.scan(&p.0).unwrap();
    let task = j.run_task(&w, &fake, o, true, |_| {}).unwrap();
    assert_eq!(task.reused, 0);
    assert_eq!(fake.batches.lock().unwrap().len(), 2);
}

#[test]
fn stale_reset_cannot_clear_new_charges() {
    let (p, w, j, o) = setup("fast");
    j.run_task(&w, &Fake::default(), o, false, |_| {}).unwrap();
    let expected = j.get_usage(&w).unwrap();
    workspace_db(&p)
        .execute(
            "INSERT OR REPLACE INTO game_usage(id,details) VALUES(1,?)",
            [r#"{"requests":3}"#],
        )
        .unwrap();
    assert!(j.reset_usage(&w, &expected).is_err());
    let current = j.get_usage(&w).unwrap();
    assert_eq!(current.requests, 3);
    j.reset_usage(&w, &current).unwrap();
    assert_eq!(j.get_usage(&w).unwrap().requests, 0);
}

#[test]
fn rebuilding_on_changed_source_rejects_stale_manual_notes() {
    let (p, w, j, mut o) = setup("expert");
    fs::write(p.script(), "label start:\n    \"Nina is my sister.\"\n").unwrap();
    j.scan(&p.0).unwrap();
    o.memory_notes.push(droplingo_model::MemoryNote {
        id: 0,
        text: "妹妹".into(),
    });
    j.prepare_expert(&w, o.clone(), Intent::Create).unwrap();
    fs::write(p.script(), "label start:\n    \"An unrelated story.\"\n").unwrap();
    j.scan(&p.0).unwrap();
    assert!(j.prepare_expert(&w, o.clone(), Intent::Replace).is_err());
    o.memory_notes.clear();
    j.prepare_expert(&w, o, Intent::Replace).unwrap();
}

fn analysis_service() -> (String, std::thread::JoinHandle<()>) {
    mock_service(serde_json::json!({"message":{"content":r#"{"terms":[],"world":"海港"}"#}}))
}

pub(super) fn mock_service(choice: Value) -> (String, std::thread::JoinHandle<()>) {
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let worker = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(&socket);
        let mut size = 0;
        loop {
            let mut line = String::new();
            assert!(reader.read_line(&mut line).unwrap() > 0);
            if line.trim().is_empty() {
                break;
            }
            if let Some(v) = line.to_lowercase().strip_prefix("content-length: ") {
                size = v.trim().parse().unwrap();
            }
        }
        let mut buf = vec![0; size];
        reader.read_exact(&mut buf).unwrap();
        let body=serde_json::json!({"choices":[choice],"usage":{"prompt_tokens":88,"completion_tokens":12,"total_tokens":100}}).to_string();
        write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
    });
    (url, worker)
}

#[test]
fn recommendations_are_reused_after_restart_but_not_after_changes() {
    use std::time::Duration;
    let (p, _, j, _) = setup("quality");
    let (url, worker) = analysis_service();
    let client =
        droplingo_model::OpenAiTranslator::new(&url, "demo", "", Duration::from_secs(2)).unwrap();
    let w = Workspace::new(p.0.join("user"), &url, "demo").with_policy(Default::default());
    let first = j.analyze_for(Some(&w), &client).unwrap();
    worker.join().unwrap();
    assert_eq!(first.world, "海港");
    assert_eq!(first.usage.requests, 1);
    drop(j);
    let j = Jobs::default();
    j.scan(&p.0).unwrap();
    let again = j
        .analyze_for(Some(&w), &client)
        .expect("must not contact the stopped model");
    assert_eq!(again.world, first.world);
    assert_eq!(again.usage.requests, 1);
    assert_eq!(serde_json::to_value(again).unwrap()["cached"], true);
    let blocked = crate::jobs::tasks::Policy {
        token_limit: 1,
        ..Default::default()
    };
    let w = w.with_policy(blocked.clone());
    assert!(j.analyze_with_cache(Some(&w), &client, true).is_err());
    assert!(j.analyze_for(Some(&w), &client).unwrap().cached);
    let other = Workspace::new(p.0.join("user"), &url, "other").with_policy(blocked);
    assert!(j.analyze_for(Some(&other), &client).is_err());
    let original = fs::read(p.script()).unwrap();
    fs::write(
        p.script(),
        "label start:\n    \"A completely new scene.\"\n",
    )
    .unwrap();
    assert!(j.analyze_for(Some(&w), &client).is_err());
    j.scan(&p.0).unwrap();
    assert!(j.analyze_for(Some(&w), &client).is_err());
    fs::write(p.script(), original).unwrap();
    j.scan(&p.0).unwrap();
    assert!(j.analyze_for(Some(&w), &client).unwrap().cached);
    workspace_db(&p)
        .execute("UPDATE analysis_cache SET payload='not json'", [])
        .unwrap();
    assert!(j.analyze_for(Some(&w), &client).is_err());
    j.clear_task(&w, "expert").unwrap();
    assert_eq!(
        workspace_db(&p)
            .query_row("SELECT count(*) FROM analysis_cache", [], |r| r
                .get::<_, usize>(0))
            .unwrap(),
        0
    );
    assert_eq!(j.get_usage(&w).unwrap().requests, 1);
}

#[test]
fn deleting_an_expert_task_during_analysis_cannot_resurrect_shared_results() {
    let (p, w, j, _) = setup("expert");
    let store = crate::store::Store::open(&p.0.join("user"), &p.0.join("game"), "fast").unwrap();
    let in_flight = store.meter(Default::default()).unwrap();
    assert!(j.clear_task(&w, "expert").is_err());
    drop(in_flight);
    j.clear_task(&w, "expert").unwrap();
}

#[test]
fn clearing_an_analysis_without_a_task_preserves_the_ledger() {
    let (p, w, j, _) = setup("quality");
    let (url, worker) = analysis_service();
    let client =
        droplingo_model::OpenAiTranslator::new(&url, "demo", "", std::time::Duration::from_secs(2))
            .unwrap();
    let w = w.with_policy(Default::default());
    j.analyze_for(Some(&w), &client).unwrap();
    worker.join().unwrap();
    assert!(j.tasks(&w).unwrap().is_empty());
    assert!(j.clear_analysis(&w).unwrap());
    assert!(!j.clear_analysis(&w).unwrap());
    assert_eq!(j.get_usage(&w).unwrap().requests, 1);
    let active = crate::store::Store::open(&p.0.join("user"), &p.0.join("game"), "fast")
        .unwrap()
        .meter(Default::default())
        .unwrap();
    assert!(j.clear_analysis(&w).is_err());
    drop(active);
}

#[test]
fn analysis_commit_must_win_cancellation_before_writing() {
    let j = Jobs::default();
    assert!(j
        .cancellable(CANCELLED, |_| {
            j.cancel().unwrap();
            assert!(j.begin_analysis_commit().is_err());
            Ok(())
        })
        .is_err());
    j.cancellable(CANCELLED, |_| {
        j.begin_analysis_commit()?;
        assert!(j.cancel().is_err());
        Ok(())
    })
    .unwrap();
}

#[test]
fn numeric_retry_only_reasks_offending_rows_with_digit_instruction() {
    struct Digits(Mutex<Vec<Vec<String>>>, bool);
    impl Brain for Digits {
        fn translate(
            &self,
            items: &[Entry],
            context: &Value,
            _: &dyn Fn() -> bool,
        ) -> Result<Vec<String>, String> {
            let mut seen = self.0.lock().unwrap();
            seen.push(items.iter().map(|i| i.source.clone()).collect());
            let repair = context["preserveDigits"] == true;
            assert_eq!(repair, seen.len() >= 2);
            Ok(items
                .iter()
                .map(|e| {
                    if e.source == "2 tickets" {
                        if self.1 && repair {
                            "2张票"
                        } else {
                            "两张票"
                        }
                    } else {
                        "到了。"
                    }
                    .to_owned()
                })
                .collect())
        }
        fn review(
            &self,
            _: &[Entry],
            _: &Value,
            _: &[String],
            _: &dyn Fn() -> bool,
        ) -> Result<Vec<String>, String> {
            unreachable!()
        }
    }
    for fixed in [true, false] {
        let (p, w, j, o) = setup("fast");
        fs::write(
            p.script(),
            "label start:\n    \"Arrived.\"\n    \"2 tickets\"\n",
        )
        .unwrap();
        j.scan(&p.0).unwrap();
        let model = Digits(Mutex::default(), fixed);
        let r = j.run_task(&w, &model, o, false, |_| {});
        let seen = model.0.lock().unwrap();
        assert_eq!(seen.len(), if fixed { 2 } else { 4 });
        assert_eq!(seen[0], ["Arrived.", "2 tickets"]);
        assert!(seen[1..].iter().all(|r| r == &["2 tickets"]));
        assert_eq!(r.unwrap().recovery.unresolved, usize::from(!fixed));
    }
}
