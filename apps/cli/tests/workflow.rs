use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Sample {
    dir: PathBuf,
    exe: PathBuf,
    dict: PathBuf,
}

impl Sample {
    fn new(name: &str, dictionary: &str) -> Self {
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "DropLingo 中文 {}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        let game = dir.join("game");
        fs::create_dir(&game).unwrap();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests");
        fs::copy(
            root.join(format!("games/{name}/game/script.rpy")),
            game.join("script.rpy"),
        )
        .unwrap();
        let exe = dir.join("星空 演示.EXE");
        // The importer only locates a neighbouring project. It must never launch the input.
        fs::write(&exe, b"test launcher marker").unwrap();
        let dict = dir.join("dictionary.json");
        fs::copy(root.join("fixtures").join(dictionary), &dict).unwrap();
        Self { dir, exe, dict }
    }
    fn game(&self) -> PathBuf {
        self.dir.join("game")
    }
    fn patch(&self) -> PathBuf {
        self.game().join("zz_droplingo.rpy")
    }
    fn cli(&self, operation: &str) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_droplingo"));
        cmd.env_remove("DROPLINGO_BASE_URL")
            .env_remove("DROPLINGO_MODEL")
            .env_remove("DROPLINGO_API_KEY")
            .arg(operation)
            .arg(&self.exe);
        cmd
    }
    fn translate(&self) -> Output {
        self.cli("translate")
            .args(["--target", "zh-CN", "--dictionary"])
            .arg(&self.dict)
            .output()
            .unwrap()
    }
}

impl Drop for Sample {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn ok(output: Output) -> Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("expected JSON from CLI")
}
fn failed(output: Output) -> String {
    assert!(!output.status.success(), "unexpected success: {:?}", output);
    let err = String::from_utf8(output.stderr).unwrap();
    assert!(!err.trim().is_empty());
    err
}

#[test]
fn default_translation_check_respects_continuations_and_quoted_examples() {
    let s = Sample::new("hello", "zh.json");
    let extra = s.game().join("extra.rpy");
    fs::write(
        &extra,
        "translate None \\\r\n    strings:\r\n    old \"Alice\"\r\n    new \"小爱\"\r\n",
    )
    .unwrap();
    assert_eq!(ok(s.translate())["count"], 9);
    assert!(!fs::read_to_string(s.patch())
        .unwrap()
        .contains("old \"Alice\""));
    fs::write(
        extra,
        "init python:\n    manual = '''Translation format:\ntranslate None strings:\n'''\n",
    )
    .unwrap();
    assert_eq!(ok(s.translate())["count"], 10);
}

#[test]
fn scan_includes_context_and_skips_localizations_and_save_data() {
    let sample = Sample::new("hello", "zh.json");
    for dir in ["tl/french", "saves", "cache"] {
        fs::create_dir_all(sample.game().join(dir)).unwrap();
        fs::write(
            sample.game().join(dir).join("other.rpy"),
            "label other:\n    \"Not source\"",
        )
        .unwrap();
    }
    let result = ok(sample.cli("scan").output().unwrap());
    assert_eq!(result["count"], 10);
    assert_eq!(result["archives"], 0);
    assert_eq!(result["compiled"], 0);
    let entry = &result["entries"][3];
    assert_eq!(entry["file"], "script.rpy");
    assert_eq!(entry["line"], 10);
    assert_eq!(entry["speaker"], "a");
    assert_eq!(entry["source"], "Good morning, [guest]!");
    assert_eq!(entry["kind"], "dialogue");
    assert_eq!(result["entries"][6]["kind"], "choice");
    assert!(!sample.patch().exists());
}

#[test]
fn english_and_japanese_install_rescan_uninstall_without_changing_originals() {
    for (name, file) in [("hello", "zh.json"), ("japanese", "ja-zh.json")] {
        let s = Sample::new(name, file);
        let script = s.game().join("script.rpy");
        let original = fs::read(&script).unwrap();
        let expected: Value = serde_json::from_slice(&fs::read(&s.dict).unwrap()).unwrap();
        let scan = ok(Command::new(env!("CARGO_BIN_EXE_droplingo"))
            .arg("scan")
            .arg(&s.dir)
            .output()
            .unwrap());
        let sources: std::collections::BTreeSet<_> = scan["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["source"].as_str().unwrap())
            .collect();
        assert_eq!(
            sources,
            expected
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect()
        );
        assert_eq!(ok(s.translate())["count"], 10);
        let content = fs::read_to_string(s.patch()).unwrap();
        for (src, dst) in expected.as_object().unwrap() {
            assert!(
                content.contains(&format!("old {}\n    new {dst}", json!(src))),
                "missing {src}"
            );
        }
        let second = ok(s.cli("scan").output().unwrap());
        assert_eq!(second["installed"], true);
        assert_eq!(second["count"], 10);
        assert_eq!(fs::read(&script).unwrap(), original);
        assert_eq!(ok(s.cli("uninstall").output().unwrap())["removed"], true);
        assert!(!s.patch().exists());
        assert_eq!(fs::read(script).unwrap(), original);
        assert_eq!(fs::read(&s.exe).unwrap(), b"test launcher marker");
    }
}

#[test]
fn no_partial_install_for_missing_or_damaged_translations() {
    let sample = Sample::new("hello", "zh.json");
    let mut map: Value = serde_json::from_slice(&fs::read(&sample.dict).unwrap()).unwrap();
    map["Good morning, [guest]!"] = json!("早上好！[new_name]");
    fs::write(&sample.dict, map.to_string()).unwrap();
    failed(sample.translate());
    assert!(!sample.patch().exists());
    fs::write(&sample.dict, "{}").unwrap();
    failed(sample.translate());
    assert!(!sample.patch().exists());
}

#[test]
fn rejects_unconfigured_service_bad_inputs_unknown_flags_and_unsupported_targets() {
    let sample = Sample::new("hello", "zh.json");
    for args in [
        &["--target", "en"][..],
        &["--another"][..],
        &["--target"][..],
        &[][..],
    ] {
        failed(sample.cli("translate").args(args).output().unwrap());
    }
    let apk = sample.dir.join("Game.apk");
    fs::write(&apk, b"x").unwrap();
    for input in [apk, sample.dir.join("missing.exe")] {
        failed(
            Command::new(env!("CARGO_BIN_EXE_droplingo"))
                .arg("scan")
                .arg(input)
                .output()
                .unwrap(),
        );
    }
    assert!(!sample.patch().exists());
}

#[test]
fn missing_and_invalid_compiled_scripts_fail_before_configuring_a_translator() {
    let s = Sample::new("hello", "zh.json");
    fs::remove_file(s.game().join("script.rpy")).unwrap();
    assert!(failed(s.cli("scan").output().unwrap()).contains("未找到"));
    fs::write(s.game().join("script.rpyc"), b"RENPY RPC2").unwrap();
    for command in ["scan", "translate"] {
        let err = failed(s.cli(command).output().unwrap());
        assert!(err.contains("script.rpyc") && err.contains("RPC2"), "{err}");
        assert!(!err.contains("DROPLINGO_BASE_URL") && !err.contains("正在翻译"));
    }
    assert!(!s.patch().exists());
}

#[test]
fn refusing_conflicts_preserves_edited_and_third_party_files() {
    let s = Sample::new("hello", "zh.json");
    fs::write(s.patch(), "third-party file").unwrap();
    failed(s.translate());
    failed(s.cli("uninstall").output().unwrap());
    assert_eq!(fs::read_to_string(s.patch()).unwrap(), "third-party file");
    fs::remove_file(s.patch()).unwrap();
    ok(s.translate());
    let edited = fs::read_to_string(s.patch()).unwrap() + "# edited\n";
    fs::write(s.patch(), &edited).unwrap();
    failed(s.translate());
    failed(s.cli("uninstall").output().unwrap());
    assert_eq!(fs::read_to_string(s.patch()).unwrap(), edited);
}

#[test]
fn exposes_help_and_version_without_a_game() {
    for flag in ["--help", "--version"] {
        let output = Command::new(env!("CARGO_BIN_EXE_droplingo"))
            .arg(flag)
            .output()
            .unwrap();
        assert!(output.status.success());
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.contains(env!("CARGO_PKG_VERSION")));
        if flag == "--help" {
            for term in [".rpy", ".rpa", "RPA-3.0", ".rpyc", "RPC2", "不启动游戏"] {
                assert!(text.contains(term), "help missing {term}");
            }
        }
    }
}

#[test]
fn mixed_project_reports_stages_on_stderr_and_only_counts_decoded_scripts() {
    let s = Sample::new("hello", "zh.json");
    fs::create_dir(s.game().join("chapter")).unwrap();
    fs::write(s.game().join("script.rpyc"), b"stale cache").unwrap();
    // Standard header plus zlib.compress(pickle.dumps({}, protocol=5)).
    let archive = b"RPA-3.0 0000000000000022 00000000\nx\x9ck\x60\xad\x9d\xa2\x07\x00\x05f\x01\xc5";
    fs::write(s.game().join("assets.rpa"), archive).unwrap();
    fs::write(
        s.game().join("chapter/scene.rpy"),
        "\u{feff}label beta:\n    \"Different.\"\n",
    )
    .unwrap();
    let output = s.cli("scan").output().unwrap();
    let progress = String::from_utf8_lossy(&output.stderr);
    for label in ["读取归档", "解析脚本", "提取文本"] {
        assert_eq!(progress.matches(label).count(), 1, "{progress}");
    }
    let data = ok(output);
    assert_eq!(data["warnings"], json!([]));
    assert_eq!(data["archives"], 1);
    assert_eq!(data["compiled"], 0);
    assert_eq!(data["count"], 11);
    assert_eq!(data["entries"][0]["file"], "chapter/scene.rpy");
    assert_eq!(
        fs::read(s.game().join("script.rpyc")).unwrap(),
        b"stale cache"
    );
    assert_eq!(fs::read(s.game().join("assets.rpa")).unwrap(), archive);
}

#[test]
fn corrupt_distribution_files_block_updating_but_do_not_block_uninstall() {
    for name in ["chapter/hidden.rpyc", "assets.rpa"] {
        let s = Sample::new("hello", "zh.json");
        ok(s.translate());
        let patch = fs::read(s.patch()).unwrap();
        let path = s.game().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"damaged").unwrap();
        for err in [
            failed(s.cli("scan").output().unwrap()),
            failed(s.translate()),
        ] {
            assert!(err.contains(name), "{err}");
            assert!(!err.contains("正在翻译"), "{err}");
        }
        assert_eq!(fs::read(s.patch()).unwrap(), patch);
        assert_eq!(ok(s.cli("uninstall").output().unwrap())["removed"], true);
        assert!(!s.patch().exists());
        assert_eq!(fs::read(path).unwrap(), b"damaged");
    }
}

#[test]
fn rejects_empty_source_and_non_utf8_with_path() {
    let s = Sample::new("hello", "zh.json");
    fs::write(s.game().join("script.rpy"), "# no text\n").unwrap();
    failed(s.cli("scan").output().unwrap());
    fs::write(s.game().join("script.rpy"), [0xff, 0x80]).unwrap();
    assert!(failed(s.cli("scan").output().unwrap()).contains("script.rpy"));
}

#[test]
fn uninstall_works_without_the_original_script_but_not_on_orphan_or_foreign_bytecode() {
    let s = Sample::new("hello", "zh.json");
    let compiled = s.patch().with_extension("rpyc");
    fs::write(&compiled, b"foreign").unwrap();
    failed(s.translate());
    failed(s.cli("uninstall").output().unwrap());
    assert_eq!(fs::read(&compiled).unwrap(), b"foreign");
    fs::remove_file(&compiled).unwrap();
    ok(s.translate());
    fs::write(&compiled, b"foreign").unwrap();
    failed(s.cli("uninstall").output().unwrap());
    assert!(s.patch().exists());
    assert_eq!(fs::read(&compiled).unwrap(), b"foreign");
    fs::remove_file(&compiled).unwrap();
    fs::remove_file(s.game().join("script.rpy")).unwrap();
    assert_eq!(ok(s.cli("uninstall").output().unwrap())["removed"], true);
}

#[test]
fn duplicate_dialogue_maps_once_updates_safely_and_preserves_last_good_patch() {
    let s = Sample::new("hello", "zh.json");
    fs::write(
        s.game().join("second.rpy"),
        "label second:\n    \"See you tomorrow.\"\n",
    )
    .unwrap();
    assert_eq!(ok(s.cli("scan").output().unwrap())["count"], 11);
    assert_eq!(ok(s.translate())["count"], 10);
    let mut data: Value = serde_json::from_slice(&fs::read(&s.dict).unwrap()).unwrap();
    data["See you tomorrow."] = json!("他说「\"明天见\"」。");
    fs::write(&s.dict, data.to_string()).unwrap();
    ok(s.translate());
    let previous = fs::read_to_string(s.patch()).unwrap();
    assert_eq!(previous.matches("old \"See you tomorrow.\"").count(), 1);
    assert!(previous.contains(r#"new "他说「\"明天见\"」。""#));
    fs::write(&s.dict, "null").unwrap();
    failed(s.translate());
    assert_eq!(fs::read_to_string(s.patch()).unwrap(), previous);
}

#[test]
fn existing_stage_blocks_translation_before_any_batch_is_sent() {
    let s = Sample::new("hello", "zh.json");
    let stage = s.game().join(".droplingo-install.tmp");
    fs::write(&stage, "other operation").unwrap();
    let error = failed(s.translate());
    assert!(!error.contains("正在翻译"), "{error}");
    assert_eq!(fs::read_to_string(stage).unwrap(), "other operation");
    assert!(!s.patch().exists());
}

fn online_translation(s: &Sample, before_reply: impl FnOnce()) -> Output {
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        time::Duration,
    };
    let replies: Value = serde_json::from_slice(&fs::read(&s.dict).unwrap()).unwrap();
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}/v1", server.local_addr().unwrap());
    let mut child = s
        .cli("translate")
        .env("DROPLINGO_BASE_URL", endpoint)
        .env("DROPLINGO_API_KEY", "test-only")
        .env("DROPLINGO_MODEL", "local-unit")
        .arg("--target")
        .arg("zh-CN")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    server.set_nonblocking(true).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(6);
    let mut socket = loop {
        if let Ok((stream, _)) = server.accept() {
            break stream;
        }
        if child.try_wait().unwrap().is_some() {
            panic!("CLI exited before requesting translations");
        }
        if std::time::Instant::now() >= deadline {
            let _ = child.kill();
            panic!("no local request received");
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    socket.set_nonblocking(false).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut reader = BufReader::new(&socket);
    let mut headers = String::new();
    loop {
        let mut line = String::new();
        assert!(reader.read_line(&mut line).unwrap() > 0);
        if line == "\r\n" {
            break;
        }
        headers.push_str(&line.to_lowercase());
    }
    assert!(headers.starts_with("post /v1/chat/completions "));
    assert!(headers.contains("authorization: bearer test-only"));
    let len: usize = headers
        .lines()
        .find_map(|s| s.strip_prefix("content-length: "))
        .unwrap()
        .parse()
        .unwrap();
    let mut body = vec![0; len];
    reader.read_exact(&mut body).unwrap();
    let request: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(request["model"], "local-unit");
    let user: Value =
        serde_json::from_str(request["messages"][1]["content"].as_str().unwrap()).unwrap();
    let items = user["items"].as_array().unwrap();
    assert_eq!(items.len(), 10);
    let list: Vec<_> = items
        .iter()
        .rev()
        .map(|item| json!({"id":item["id"],"text":replies[item["source"].as_str().unwrap()]}))
        .collect();
    let reply =
        json!({"choices":[{"message":{"content":json!({"translations":list}).to_string()}}]})
            .to_string();
    before_reply();
    write!(socket,"HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n{}",reply.len(),reply).unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(!String::from_utf8_lossy(&result.stderr).contains("test-only"));
    result
}

#[test]
fn online_cli_uses_configured_model_and_installs_the_same_checked_patch() {
    let s = Sample::new("hello", "zh.json");
    let result = online_translation(&s, || {});
    assert_eq!(ok(result)["count"], 10);
    let installed = fs::read_to_string(s.patch()).unwrap();
    assert!(installed.contains("早上好，[guest]！"));
    assert!(!installed.contains("test-only"));
}

#[test]
fn online_update_rechecks_source_and_archives_before_replacing_the_old_patch() {
    let s = Sample::new("hello", "zh.json");
    ok(s.translate());
    let previous = fs::read(s.patch()).unwrap();
    let mut replies: Value = serde_json::from_slice(&fs::read(&s.dict).unwrap()).unwrap();
    replies["Alice"] = json!("艾丽丝");
    fs::write(&s.dict, replies.to_string()).unwrap();

    // Keep the number of entries, file length and line numbers unchanged.
    let script = s.game().join("script.rpy");
    let original = fs::read_to_string(&script).unwrap();
    let error = failed(online_translation(&s, || {
        fs::write(&script, original.replace("Alice", "Elise")).unwrap();
    }));
    assert!(error.contains("重新扫描"), "{error}");
    assert_eq!(fs::read(s.patch()).unwrap(), previous);
    fs::write(script, original).unwrap();

    // RPA-3.0 with a one-byte member named zz_droplingo.rpyc.
    let archive = b"RPA-3.0 0000000000000023 00000000\nAx\x9ck\x60\x9d\xaa\xc8\x00\x01\xb5Sz\x04\xab\xaa\xe2S\x8a\xf2\x0br2\xf3\xd2\xf3\xf5\x8a\n*\x93\xa7\xc4N\xf1V\xf2fl\x9b\x92X\xac\x07\x00\x1dB\x0eQ";
    let error = failed(online_translation(&s, || {
        fs::write(s.game().join("update.rpa"), archive).unwrap();
    }));
    assert!(error.contains("update.rpa!zz_droplingo.rpyc"), "{error}");
    for stage in ["读取归档", "解析脚本", "提取文本"] {
        assert_eq!(error.matches(stage).count(), 1, "{error}");
    }
    assert_eq!(fs::read(s.patch()).unwrap(), previous);
}

#[test]
fn refusing_unrelated_renpy_compiled_file_preserves_both_files() {
    let s = Sample::new("hello", "zh.json");
    ok(s.translate());
    let path = s.patch().with_extension("rpyc");
    let other = [b"RENPY RPC2".as_slice(), &[0; 120]].concat();
    fs::write(&path, &other).unwrap();
    failed(s.cli("uninstall").output().unwrap());
    assert_eq!(fs::read(path).unwrap(), other);
    assert!(s.patch().exists());
}

#[test]
fn existing_default_language_table_protects_only_its_keys_while_foreign_languages_do_not() {
    let s = Sample::new("hello", "zh.json");
    for location in ["extra.rpy", "tl/alias/other.rpy"] {
        let path = s.game().join(location);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let table = "translate  None  strings : # originals\n    old \"Alice\"\n    new \"小爱\"\n";
        fs::write(&path, table).unwrap();
        let report = ok(s.cli("scan").output().unwrap());
        assert_eq!(report["excluded"], json!(["Alice"]));
        assert_eq!(report["originalUnique"], 10);
        assert_eq!(ok(s.translate())["count"], 9);
        assert!(!fs::read_to_string(s.patch())
            .unwrap()
            .contains("old \"Alice\""));
        assert_eq!(fs::read_to_string(&path).unwrap(), table);
        fs::write(&path, table.replace("None", "french")).unwrap();
    }
    assert_eq!(ok(s.translate())["count"], 10);
}

#[test]
fn preflight_rejects_bad_controls_before_looking_up_any_translation() {
    let s = Sample::new("hello", "zh.json");
    fs::write(
        s.game().join("script.rpy"),
        "label start:\n    \"No dictionary entry\"\n    \"Late [missing\"\n",
    )
    .unwrap();
    let err = failed(s.translate());
    assert!(
        err.contains("script.rpy") && err.contains("3") && err.contains("括号"),
        "{err}"
    );
    assert!(!s.patch().exists());
}

#[test]
fn glossary_does_not_change_plain_numbers() {
    let s = Sample::new("hello", "zh.json");
    fs::write(
        s.game().join("script.rpy"),
        "label start:\n    \"Buy 10 for 250 gold?\"\n",
    )
    .unwrap();
    fs::write(
        &s.dict,
        json!({"Buy 10 for 250 gold?":"花25金币买100件？"}).to_string(),
    )
    .unwrap();
    failed(s.translate());
    fs::write(
        &s.dict,
        json!({"Buy 10 for 250 gold?":"花250金币买10件？"}).to_string(),
    )
    .unwrap();
    ok(s.translate());
}

fn native_fixture(lang: &str, extra: &str) -> Sample {
    let s = Sample::new("hello", "zh.json");
    fs::write(
        s.game().join("script.rpy"),
        r#"screen options():
    textbutton _("Start") action Start()
    textbutton "中文" action Language("zh_CN")
label start:
    "Morning." id start_a
    a "Evening." id start_b
"#,
    )
    .unwrap();
    let dir = s.game().join("tl").join(lang);
    fs::create_dir_all(dir.join("fonts")).unwrap();
    fs::write(dir.join("fonts/regular.otf"), b"font presence only").unwrap();
    if !extra.is_empty() {
        fs::write(dir.join("story.rpy"), extra).unwrap();
    }
    s
}

#[test]
fn native_chinese_anchors_dialogue_and_interface_without_changing_patch_input() {
    let s = native_fixture(
        "zh_CN",
        r#"translate zh_CN start_a:
    "早晨。"
translate zh_CN start_b:
    a "晚上。"
translate zh_CN strings:
    old "Start"
    new "开始"
    old "Not in this game"
    new "其他"
"#,
    );
    let report = ok(s.cli("scan").output().unwrap());
    let n = &report["nativeChinese"];
    assert_eq!(n["status"], "likely");
    assert_eq!(n["language"], "zh_CN");
    assert_eq!(n["storyTotal"], 2);
    assert_eq!(n["storyMatched"], 2);
    assert_eq!(n["storyTranslated"], 2);
    assert_eq!(n["stringsMatched"], 1);
    assert_eq!(n["stringsTranslated"], 1);
    assert_eq!(n["hasFont"], true);
    assert_eq!(n["hasSwitch"], true);
    assert_eq!(report["count"], 4);
    assert_eq!(report["installed"], false);
}

#[test]
fn native_chinese_does_not_add_different_locales_or_count_empty_unchanged_and_unrelated_lines() {
    let s = native_fixture(
        "schinese",
        r#"translate schinese start_a:
    "早晨。"
translate schinese start_b:
    a "Evening."
translate schinese strings:
    old "Start"
    new ""
translate tchinese start_b:
    a "晚上。"
translate schinese obsolete:
    "不属于当前版本。"
"#,
    );
    let scan = ok(s.cli("scan").output().unwrap());
    let n = &scan["nativeChinese"];
    assert_eq!(n["status"], "partial");
    assert_eq!(n["storyMatched"], 2);
    assert_eq!(n["storyTranslated"], 1);
    assert_eq!(n["empty"], 1);
    assert_eq!(n["unchanged"], 1);
}

#[test]
fn native_chinese_font_and_button_alone_are_not_translations() {
    for (lang, extra, expected) in [
        ("zh_CN", "", "none"),
        ("zh_CN", "# empty template", "unknown"),
        ("chinese", "translate chinese start_a:\n    pass", "unknown"),
        (
            "japanese",
            "translate japanese start_a:\n    \"朝です。\"",
            "none",
        ),
        (
            "chinese",
            "translate chinese strings:\n    old \"Start\"\n    new \"开始\"",
            "partial",
        ),
        (
            "chinese",
            "translate chinese start_a:\n    \"\"\ntranslate chinese start_b:\n    \"Evening.\"",
            "unknown",
        ),
        (
            "schinese",
            "translate schinese not_here:\n    \"你好\"",
            "unknown",
        ),
    ] {
        let s = native_fixture(lang, extra);
        let scan = ok(s.cli("scan").output().unwrap());
        assert_eq!(scan["nativeChinese"]["status"], expected, "{lang}: {extra}");
    }
}

#[test]
fn native_chinese_ignores_non_dialogue_and_requires_evidence_for_unlabelled_story() {
    let s = native_fixture(
        "chinese",
        r#"translate chinese start_a:
    voice "早晨.ogg"
translate chinese start_b:
    play sound "晚上.ogg"
"#,
    );
    let scan = ok(s.cli("scan").output().unwrap());
    assert_eq!(scan["nativeChinese"]["status"], "unknown");
    assert_eq!(scan["nativeChinese"]["storyMatched"], 0);

    let s = native_fixture(
        "chinese",
        r#"translate chinese start_a:
    "早晨。"
translate chinese start_b:
    a "晚上。"
"#,
    );
    fs::write(
        s.game().join("more.rpy"),
        "label more:\n    \"Another line.\"\n",
    )
    .unwrap();
    let scan = ok(s.cli("scan").output().unwrap());
    assert_eq!(scan["nativeChinese"]["status"], "partial");
}

#[test]
fn native_chinese_duplicate_keys_do_not_mask_subsequent_dialogue() {
    let s = native_fixture(
        "chinese",
        r#"translate chinese strings:
    old "Start"
    new "开始"
    old "Start"
    new "开始游戏"
translate chinese start_a:
    "早晨。"
translate chinese start_b:
    a "晚上。"
"#,
    );
    let scan = ok(s.cli("scan").output().unwrap());
    let n = &scan["nativeChinese"];
    assert_eq!(n["status"], "partial");
    assert_eq!(n["limited"], true);
    assert_eq!(n["storyTranslated"], 2);
}
