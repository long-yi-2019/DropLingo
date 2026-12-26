//! A local fixture or the exact model and endpoint verified by the operator.
use droplingo_desktop::settings::SettingsStore;
use droplingo_model::OpenAiTranslator;
use serde_json::Value;
use std::{
    env, fs,
    path::{Path, PathBuf},
    time::Duration,
};

pub const MODEL: &str = "deepseek-v4.1-flash-1214";
const HOST: &str = "open.bohrium.com";
pub const IO: &str = "Study storage error";
pub fn check_manifest(path: &Path, budget: &Value, resume: bool) -> Result<(), String> {
    let file = path.join("limits.json");
    if resume {
        let saved: Value =
            serde_json::from_slice(&fs::read(file).map_err(|_| IO)?).map_err(|_| IO)?;
        if saved != *budget {
            return Err("Authorization changed; refusing to resume".into());
        }
    } else {
        fs::create_dir(path)
            .map_err(|_| "Study already exists; use --resume with identical limits")?;
        fs::write(file, budget.to_string()).map_err(|_| IO)?;
    }
    Ok(())
}

pub fn route(port: Option<u16>) -> Result<(String, OpenAiTranslator), String> {
    if let Some(port) = port {
        let endpoint = format!("http://127.0.0.1:{port}/v1");
        let client = OpenAiTranslator::new(&endpoint, "loopback", "", Duration::from_secs(20))?;
        return Ok((endpoint, client));
    }
    let dir = PathBuf::from(env::var_os("LOCALAPPDATA").ok_or(IO)?).join("DropLingo");
    let settings = SettingsStore::new(dir);
    let prefs = settings.get()?;
    let client = settings.translator()?;
    if prefs.model != MODEL
        || client.service_host() != HOST
        || !client.is_direct()
        || !prefs.has_key
    {
        return Err("Saved provider or generation mode does not match".into());
    }
    Ok((prefs.base_url, client))
}
