use super::*;
use serde_json::json;
use std::{
    fs,
    sync::atomic::{AtomicUsize, Ordering},
};

struct TempDir(PathBuf);

impl TempDir {
    fn create() -> Self {
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "DropLingo 模型设置 {}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn store(&self) -> SettingsStore {
        SettingsStore::new(self.0.clone())
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const REMOTE: &str = "https://provider.example/v1";
const KEY: &str = "fake-key-session-123";

fn input(endpoint: &str, key: &str, remember: bool) -> SettingsInput {
    serde_json::from_value(json!({
        "baseUrl": endpoint,
        "model": " test-model ",
        "apiKey": key,
        "rememberKey": remember,
    }))
    .unwrap()
}

#[test]
fn new_install_has_no_preselected_service_and_cannot_translate() {
    let tmp = TempDir::create();
    let store = tmp.store();
    let view = store.get().unwrap();
    assert!(view.base_url.is_empty() && view.model.is_empty());
    assert!(!view.configured && !view.has_key && !view.remember_key);
    assert!(store.translator().is_err());
    assert_eq!(fs::read_dir(&tmp.0).unwrap().count(), 0);
}

#[test]
fn session_key_survives_model_edits_but_never_reaches_ipc_or_disk() {
    let tmp = TempDir::create();
    let store = tmp.store();
    let view = store.save(input(REMOTE, KEY, false)).unwrap();
    assert_eq!(
        serde_json::to_value(view).unwrap(),
        json!({
            "baseUrl":REMOTE, "model":"test-model", "configured":true,
            "hasKey":true, "rememberKey":false,"policy":Policy::default()
        })
    );
    let mut edit = input(REMOTE, "", false);
    edit.model = "other-model".into();
    assert!(store.save(edit).unwrap().configured);
    assert!(store.translator().is_ok());
    assert_eq!(fs::read_dir(&tmp.0).unwrap().count(), 1);
    let text = fs::read_to_string(tmp.0.join("settings.json")).unwrap();
    assert!(!text.contains(KEY));
    let restored = tmp.store().get().unwrap();
    assert_eq!(restored.base_url, REMOTE);
    assert_eq!(restored.model, "other-model");
    assert!(!restored.configured && !restored.has_key);
}

#[test]
fn changed_endpoint_or_bad_config_cannot_reuse_or_overwrite_current_session() {
    let tmp = TempDir::create();
    let store = tmp.store();
    store.save(input(REMOTE, KEY, false)).unwrap();
    for candidate in [
        input("https://provider.example/other", "", false),
        input("https://another.example/v1", "", false),
        input("http://another.example/v1", KEY, false),
        input("https://provider.example/v1?key=do-not-print", KEY, false),
        input(REMOTE, "bad\nheader", false),
    ] {
        let Err(err) = store.save(candidate) else {
            panic!("expected validation failure")
        };
        assert!(!err.contains(KEY) && !err.contains("do-not-print"));
    }
    let view = store.get().unwrap();
    assert_eq!(view.base_url, REMOTE);
    assert!(view.configured && view.has_key);
    assert_eq!(tmp.store().get().unwrap().base_url, REMOTE);
}

#[test]
fn loopback_without_key_is_ready_even_after_restart() {
    let tmp = TempDir::create();
    let view = tmp
        .store()
        .save(input("  http://127.0.0.1:11434/v1 ", "", false))
        .unwrap();
    assert!(view.configured && !view.has_key);
    assert_eq!(view.base_url, "http://127.0.0.1:11434/v1");
    assert!(tmp.store().get().unwrap().configured);
}

#[test]
fn invalid_json_is_recoverable_without_echoing_private_contents() {
    let tmp = TempDir::create();
    fs::write(tmp.0.join("settings.json"), format!("invalid {KEY}")).unwrap();
    let store = tmp.store();
    let Err(err) = store.get() else {
        panic!("expected read error")
    };
    assert!(!err.contains(KEY));
    assert!(store.save(input(REMOTE, KEY, false)).unwrap().configured);
    assert_eq!(tmp.store().get().unwrap().base_url, REMOTE);
}

#[path = "../../../model/tests/support/mod.rs"]
mod support;

fn valid_response() -> String {
    let text = json!({"translations":[{"id":0,"text":"你好！"}]}).to_string();
    support::http(
        200,
        &json!({"choices":[{"message":{"content":text}}]}).to_string(),
    )
}

#[test]
fn test_button_probes_the_draft_without_replacing_the_selected_service_or_sending_its_key() {
    let tmp = TempDir::create();
    let store = tmp.store();
    store.save(input(REMOTE, KEY, false)).unwrap();
    let (result, requests) = support::serve(&[valid_response()], |url| {
        store.test_connection(input(&url, "", false))
    });
    result.unwrap();
    assert_eq!(requests.len(), 1);
    assert!(!requests[0]
        .headers
        .to_ascii_lowercase()
        .contains("authorization"));
    assert_eq!(requests[0].body["model"], "test-model");
    let content = requests[0].body["messages"][1]["content"].as_str().unwrap();
    let probe: serde_json::Value = serde_json::from_str(content).unwrap();
    assert_eq!(probe["items"].as_array().unwrap().len(), 1);
    assert_eq!(probe["items"][0]["source"], "Hello!");
    assert_eq!(store.get().unwrap().base_url, REMOTE);
    assert_eq!(tmp.store().get().unwrap().base_url, REMOTE);
}

#[test]
fn testing_current_endpoint_reuses_key_but_checks_actual_translation_protocol() {
    let tmp = TempDir::create();
    let store = tmp.store();
    let (_, requests) = support::serve(
        &[
            support::http(401, KEY),
            support::http(200, "{}"),
            valid_response(),
        ],
        |url| {
            store.save(input(&url, KEY, false)).unwrap();
            for _ in 0..2 {
                let err = store.test_connection(input(&url, "", false)).unwrap_err();
                assert!(!err.contains(KEY));
            }
            store.test_connection(input(&url, "", false)).unwrap();
        },
    );
    assert_eq!(requests.len(), 3);
    assert!(requests
        .iter()
        .all(|req| req.headers.contains(&format!("Bearer {KEY}"))));
}

use std::sync::{atomic::AtomicBool, Arc};

#[derive(Default)]
struct MemoryVault {
    value: Mutex<Option<Vec<u8>>>,
    offline: AtomicBool,
}

impl Vault for Arc<MemoryVault> {
    fn load(&self) -> Option<Vec<u8>> {
        if self.offline.load(Ordering::Relaxed) {
            return None;
        }
        self.value.lock().unwrap().clone()
    }

    fn set(&self, data: Option<&[u8]>) -> Result<(), String> {
        if self.offline.load(Ordering::Relaxed) {
            return Err("模拟凭据服务不可用".into());
        }
        *self.value.lock().unwrap() = data.map(<[u8]>::to_vec);
        Ok(())
    }
}

#[test]
fn remembered_key_is_restored_only_for_its_original_endpoint_and_can_be_forgotten() {
    let tmp = TempDir::create();
    let vault = Arc::new(MemoryVault::default());
    let open = || SettingsStore::with_vault(tmp.0.clone(), Box::new(vault.clone()));
    let config = tmp.0.join("settings.json");
    let store = open();
    store.save(input(REMOTE, KEY, false)).unwrap();
    store.save(input(REMOTE, "", true)).unwrap();
    let actual = fs::read_to_string(&config).unwrap();
    assert!(!actual.contains(KEY));
    let restored = open().get().unwrap();
    assert!(restored.has_key && restored.remember_key && restored.configured);

    fs::write(&config, actual.replace(REMOTE, "https://other.example/v1")).unwrap();
    let redirected = open();
    assert!(!redirected.get().unwrap().has_key);
    assert!(redirected.translator().is_err());
    fs::write(&config, &actual).unwrap();

    // Forgetting the stored copy keeps the current session usable.
    let resumed = open();
    let view = resumed.save(input(REMOTE, "", false)).unwrap();
    assert!(!view.remember_key && view.has_key && view.configured);
    assert!(resumed.translator().is_ok());
    assert!(!open().get().unwrap().configured);
    fs::write(&config, &actual).unwrap();
    assert!(!open().get().unwrap().has_key);
}

#[test]
fn session_only_save_forgets_the_key_after_settings_are_deleted() {
    verify_session_only_recovery(|config| fs::remove_file(config).unwrap());
}

#[test]
fn session_only_save_forgets_the_key_after_settings_are_corrupted() {
    verify_session_only_recovery(|config| fs::write(config, "{broken").unwrap());
}

fn verify_session_only_recovery(damage: impl FnOnce(&Path)) {
    let tmp = TempDir::create();
    let vault = Arc::new(MemoryVault::default());
    let open = || SettingsStore::with_vault(tmp.0.clone(), Box::new(vault.clone()));
    let config = tmp.0.join("settings.json");
    open().save(input(REMOTE, KEY, true)).unwrap();
    let backup = fs::read(&config).unwrap();
    assert!(open().get().unwrap().has_key);

    damage(&config);
    let session = open();
    let view = session
        .save(input(REMOTE, "session-replacement", false))
        .unwrap();
    assert!(view.has_key && view.configured && !view.remember_key);
    // Restoring the former public preferences must not revive a forgotten key.
    fs::write(&config, backup).unwrap();
    assert!(!open().get().unwrap().has_key);
}

#[test]
fn unavailable_vault_does_not_break_session_only_mode_or_publish_replacement_preferences() {
    let tmp = TempDir::create();
    let vault = Arc::new(MemoryVault::default());
    let open = || SettingsStore::with_vault(tmp.0.clone(), Box::new(vault.clone()));
    vault.offline.store(true, Ordering::Relaxed);
    let store = open();
    store.save(input(REMOTE, KEY, false)).unwrap();
    assert!(store
        .save(input("https://new.example/v1", KEY, true))
        .is_err());
    assert_eq!(store.get().unwrap().base_url, REMOTE);
    assert_eq!(open().get().unwrap().base_url, REMOTE);
    assert_eq!(fs::read_dir(&tmp.0).unwrap().count(), 1);
    vault.offline.store(false, Ordering::Relaxed);
    store.save(input(REMOTE, KEY, true)).unwrap();
    vault.offline.store(true, Ordering::Relaxed);
    let resumed = open();
    let view = resumed.get().unwrap();
    assert!(view.remember_key && !view.configured && !view.has_key);
    assert_eq!(view.base_url, REMOTE);
    vault.offline.store(false, Ordering::Relaxed);
    resumed.save(input(REMOTE, "replacement", true)).unwrap();
    assert!(open().get().unwrap().configured);
}

#[test]
fn failed_json_publish_preserves_the_old_windows_credential() {
    let tmp = TempDir::create();
    let vault = Arc::new(MemoryVault::default());
    let open = || SettingsStore::with_vault(tmp.0.clone(), Box::new(vault.clone()));
    let store = open();
    store.save(input(REMOTE, KEY, true)).unwrap();
    let file = tmp.0.join("settings.json");
    let original = fs::read(&file).unwrap();
    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();
    assert!(store
        .save(input("https://new.example/v1", "replacement", true))
        .is_err());
    fs::remove_dir(&file).unwrap();
    fs::write(&file, original).unwrap();
    assert!(open().get().unwrap().configured);
    assert_eq!(store.get().unwrap().base_url, REMOTE);
}

#[cfg(windows)]
#[test]
#[ignore = "Requires Windows Credential Manager. Uses one disposable test-only target."]
fn windows_vault_round_trip() {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let tmp = TempDir::create();
    let target = tmp.0.join(format!("isolated-{nonce}"));
    let cleanup = SystemVault::new(&target);
    assert!(cleanup.load().is_none());
    struct Guard(SystemVault);
    impl Drop for Guard {
        fn drop(&mut self) {
            let _ = self.0.set(None);
        }
    }
    let guard = Guard(cleanup);
    SettingsStore::new(target.clone())
        .save(input(REMOTE, KEY, true))
        .unwrap();
    let restored = SettingsStore::new(target);
    let view = restored.get().unwrap();
    assert!(view.configured && view.has_key && view.remember_key);
    restored.save(input(REMOTE, "", false)).unwrap();
    assert!(guard.0.load().is_none());
}

#[test]
fn probe_rejects_inserted_runtime_tags_even_if_response_json_is_valid() {
    let tmp = TempDir::create();
    let bad = json!({"translations":[{"id":0,"text":"你好，[player]！"}]}).to_string();
    let body = json!({"choices":[{"message":{"content":bad}}]}).to_string();
    let (result, _) = support::serve(&[support::http(200, &body)], |url| {
        tmp.store().test_connection(input(&url, "", false))
    });
    assert!(result.is_err());
}

#[test]
fn translator_uses_the_latest_saved_key_after_restart() {
    let tmp = TempDir::create();
    let vault = Arc::new(MemoryVault::default());
    let open = || SettingsStore::with_vault(tmp.0.clone(), Box::new(vault.clone()));
    let (_, requests) = support::serve(&[valid_response()], |url| {
        open().save(input(&url, KEY, true)).unwrap();
        open().save(input(&url, "new-test-key", true)).unwrap();
        let mut translator = open().translator().unwrap();
        let reply = translator
            .translate(&[Entry {
                source: "Hello.".into(),
                kind: Kind::Narration,
                speaker: None,
                line: 1,
                file: "script.rpy".into(),
            }])
            .unwrap();
        assert_eq!(reply, ["你好！"]);
    });
    assert_eq!(requests.len(), 1);
    assert!(requests[0].headers.contains("Bearer new-test-key"));
    assert!(!requests[0].headers.contains(KEY));
}

#[test]
fn budget_survives_restart_and_invalid_prices_cannot_replace_it() {
    let tmp = TempDir::create();
    let store = tmp.store();
    let input = |cost: f64| {
        serde_json::from_value(json!({
        "baseUrl":"http://localhost:9090/v1","model":"offline","apiKey":"","rememberKey":false,
        "policy":{"inputPrice":2,"cachedPrice":0.25,"outputPrice":6,"costLimit":cost,"tokenLimit":32000}
    })).unwrap()
    };
    store.save(input(1.0)).unwrap();
    let prefs = serde_json::to_value(tmp.store().get().unwrap()).unwrap();
    assert_eq!(prefs["policy"]["tokenLimit"], 32000);
    assert_eq!(prefs["policy"]["cachedPrice"], 0.25);
    assert!(store.save(input(-1.)).is_err());
    assert_eq!(
        serde_json::to_value(tmp.store().get().unwrap()).unwrap(),
        prefs
    );
}

#[test]
fn a_stale_window_cannot_send_with_an_outdated_budget() {
    let tmp = TempDir::create();
    let first = tmp.store();
    first
        .save(input("http://localhost:9000", "", false))
        .unwrap();
    let stale = tmp.store();
    assert!(stale.task_provider().is_ok());
    let mut changed = input("http://localhost:9000", "", false);
    changed.policy.token_limit = 200;
    first.save(changed).unwrap();
    assert!(stale.task_provider().is_err());
    assert!(first.task_provider().is_ok());
}
