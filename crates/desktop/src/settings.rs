//! Desktop model preferences. Never send secrets back to the webview.
use droplingo_core::{Entry, Kind, Translator};
use droplingo_model::{usage::Policy, OpenAiTranslator};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub policy: Policy,
    pub base_url: String,
    pub model: String,
    pub has_key: bool,
    pub remember_key: bool,
    pub configured: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsInput {
    #[serde(default)]
    pub policy: Policy,
    pub base_url: String,
    pub model: String,
    pub api_key: String,
    pub remember_key: bool,
}

// The API key is intentionally absent from the only type serialized to disk.
#[derive(Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Preferences {
    #[serde(default)]
    policy: Policy,
    base_url: String,
    model: String,
    remember_key: bool,
    requires_key: bool,
}

#[derive(Default)]
struct Session {
    prefs: Preferences,
    key: String,
}

impl Session {
    fn read(dir: &Path, vault: &dyn Vault) -> Result<Self, String> {
        let data = match fs::read(dir.join("settings.json")) {
            Ok(data) => data,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(_) => return Err("无法读取模型设置，请检查目录权限。".into()),
        };
        let prefs: Preferences =
            serde_json::from_slice(&data).map_err(|_| "模型设置文件损坏，请重新填写并保存。")?;
        // Bind the saved secret inside the vault, independent of the editable file.
        // Keep the non-secret fields usable if the credential is missing or unreadable.
        let key = if prefs.remember_key {
            vault
                .load()
                .and_then(|data| serde_json::from_slice::<(String, String)>(&data).ok())
                .filter(|(endpoint, _)| endpoint == &prefs.base_url)
                .map(|(_, key)| key)
                .unwrap_or_default()
        } else {
            String::new()
        };
        Ok(Self { prefs, key })
    }

    fn proposed(input: SettingsInput, current: Option<&Self>) -> Self {
        let base_url = input.base_url.trim().to_owned();
        let mut key = input.api_key.trim().to_owned();
        if key.is_empty() {
            if let Some(old) = current.filter(|s| s.prefs.base_url == base_url) {
                key.clone_from(&old.key);
            }
        }
        let prefs = Preferences {
            policy: input.policy,
            base_url,
            model: input.model.trim().to_owned(),
            remember_key: input.remember_key && !key.is_empty(),
            requires_key: !key.is_empty(),
        };
        Self { prefs, key }
    }

    fn view(&self) -> Settings {
        let has_key = !self.key.is_empty();
        Settings {
            policy: self.prefs.policy.clone(),
            base_url: self.prefs.base_url.clone(),
            model: self.prefs.model.clone(),
            has_key,
            remember_key: self.prefs.remember_key,
            configured: !self.prefs.base_url.is_empty()
                && !self.prefs.model.is_empty()
                && (!self.prefs.requires_key || has_key),
        }
    }

    fn client(&self, timeout: Duration) -> Result<OpenAiTranslator, String> {
        if self.prefs.requires_key && self.key.is_empty() {
            return Err("请重新填写 API Key 并保存。".into());
        }
        OpenAiTranslator::new(&self.prefs.base_url, &self.prefs.model, &self.key, timeout)
    }
}

trait Vault: Send + Sync {
    fn load(&self) -> Option<Vec<u8>>;
    fn set(&self, data: Option<&[u8]>) -> Result<(), String>;
}

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::SystemVault;

#[cfg(not(windows))]
struct SystemVault;

#[cfg(not(windows))]
impl SystemVault {
    fn new(_path: &Path) -> Self {
        Self
    }
}

#[cfg(not(windows))]
impl Vault for SystemVault {
    fn load(&self) -> Option<Vec<u8>> {
        None
    }
    fn set(&self, _: Option<&[u8]>) -> Result<(), String> {
        Err("此环境无法访问 Windows 凭据管理器，请取消勾选记住密钥。".into())
    }
}

pub struct SettingsStore {
    dir: PathBuf,
    vault: Box<dyn Vault>,
    current: Mutex<Result<Session, String>>,
}

const BUSY: &str = "设置状态异常，请重新打开应用。";
const WRITE_FAILED: &str = "无法保存模型设置，请检查目录权限或磁盘空间。";

impl SettingsStore {
    pub fn new(dir: PathBuf) -> Self {
        let vault = SystemVault::new(&dir);
        Self::with_vault(dir, Box::new(vault))
    }

    fn with_vault(dir: PathBuf, vault: Box<dyn Vault>) -> Self {
        let current = Mutex::new(Session::read(&dir, vault.as_ref()));
        Self {
            dir,
            current,
            vault,
        }
    }

    pub fn get(&self) -> Result<Settings, String> {
        self.current
            .lock()
            .map_err(|_| BUSY)?
            .as_ref()
            .map(Session::view)
            .map_err(Clone::clone)
    }

    pub fn save(&self, input: SettingsInput) -> Result<Settings, String> {
        let mut current = self.current.lock().map_err(|_| BUSY)?;
        let next = Session::proposed(input, current.as_ref().ok());
        next.prefs.policy.validate()?;
        // Validate using the same URL and header rules as the actual request.
        next.client(Duration::from_secs(90))?;
        let data = serde_json::to_vec_pretty(&next.prefs).map_err(|_| WRITE_FAILED)?;
        fs::create_dir_all(&self.dir).map_err(|_| WRITE_FAILED)?;
        let stage = self
            .dir
            .join(format!(".settings-{}.tmp", std::process::id()));
        let mut file = fs::File::create_new(&stage).map_err(|_| WRITE_FAILED)?;
        let result = (|| {
            file.write_all(&data)
                .and_then(|_| file.sync_all())
                .map_err(|_| WRITE_FAILED)?;
            drop(file);
            // A missing or broken settings file can leave a credential in this
            // profile's private slot. Forget it even if the old flag is gone.
            let previous = self.vault.load();
            let update_key = next.prefs.remember_key
                || previous.is_some()
                || current.as_ref().is_ok_and(|old| old.prefs.remember_key);
            if update_key {
                let credential = next
                    .prefs
                    .remember_key
                    .then(|| serde_json::to_vec(&(&next.prefs.base_url, &next.key)))
                    .transpose()
                    .map_err(|_| WRITE_FAILED)?;
                self.vault.set(credential.as_deref())?;
            }
            if fs::rename(&stage, self.dir.join("settings.json")).is_err() {
                // Keep the former session and credential if publication fails.
                if update_key && self.vault.set(previous.as_deref()).is_err() {
                    return Err("保存失败且未能恢复原凭据，请检查 Windows 凭据管理器。".into());
                }
                return Err(WRITE_FAILED.into());
            }
            Ok::<(), String>(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&stage);
        }
        result?;
        let view = next.view();
        *current = Ok(next);
        Ok(view)
    }

    pub fn test_connection(&self, input: SettingsInput) -> Result<(), String> {
        let draft = {
            let current = self.current.lock().map_err(|_| BUSY)?;
            Session::proposed(input, current.as_ref().ok())
        };
        // Probe the same chat protocol as translation, without sending any script.
        let mut translator = draft.client(Duration::from_secs(15))?;
        const PROBE: &str = "Hello!";
        let reply = translator.translate(&[Entry {
            source: PROBE.into(),
            kind: Kind::Narration,
            speaker: None,
            file: String::new(),
            line: 1,
        }])?;
        droplingo_core::validate(PROBE, &reply[0])
    }

    pub fn translator(&self) -> Result<OpenAiTranslator, String> {
        self.current
            .lock()
            .map_err(|_| BUSY)?
            .as_ref()
            .map_err(Clone::clone)?
            .client(Duration::from_secs(90))
    }

    pub fn workspace(&self) -> Result<crate::jobs::tasks::Workspace, String> {
        let prefs = self.get()?;
        Ok(crate::jobs::tasks::Workspace::new(
            self.dir.clone(),
            &prefs.base_url,
            &prefs.model,
        ))
    }

    /// Bind work to exactly the provider we send it to, even if another
    /// settings command is received during the translation.
    pub fn task_provider(
        &self,
    ) -> Result<(crate::jobs::tasks::Workspace, OpenAiTranslator), String> {
        let guard = self.current.lock().map_err(|_| BUSY)?;
        let state = guard.as_ref().map_err(Clone::clone)?;
        let data = fs::read(self.dir.join("settings.json"))
            .map_err(|_| "无法读取最新模型设置，请检查后重试。")?;
        let disk: Preferences =
            serde_json::from_slice(&data).map_err(|_| "模型设置文件损坏，请重新填写并保存。")?;
        if disk != state.prefs {
            return Err("其他窗口已修改服务或预算，请重新打开应用后再试。".into());
        }
        let w = crate::jobs::tasks::Workspace::new(
            self.dir.clone(),
            &state.prefs.base_url,
            &state.prefs.model,
        )
        .with_policy(state.prefs.policy.clone());
        Ok((w, state.client(Duration::from_secs(90))?))
    }
}

#[cfg(test)]
mod tests;
