// GPL-3.0-only. Additional permission for patch output: see PATCH-EXCEPTION.txt at the repository root.
//! Data-only translation packages. A standalone ZIP is export-only.
mod archive;
mod portable;
pub use portable::{write_zip, write_zip_with_lookups};

use crate::jobs::tasks::check_terms;
use droplingo_core::{validate, Entry, Kind};
use droplingo_model::Term;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    borrow::Cow,
    collections::{BTreeMap, HashMap, HashSet},
    path::Path,
};

const MAX_ROWS: usize = 500_000;
const MAX_LINE: usize = 1 << 20;
const INVALID: &str = "补丁包数据缺失、损坏或格式不受支持。";
const INCOMPLETE: &str = "译文与本次扫描不完整或不一致，请先生成完整补丁。";
const WRONG_GAME: &str = "剧情文本或语境匹配不足，无法确认是同一游戏。请核对游戏和补丁版本。";

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn is_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Metadata {
    pub game_name: String,
    pub game_version: String,
    pub author: String,
    pub patch_version: String,
}

impl Metadata {
    fn check(&self) -> Result<(), String> {
        if self.game_name.trim().is_empty() || self.patch_version.trim().is_empty() {
            return Err("请填写游戏名和补丁版本。".into());
        }
        for field in [
            &self.game_name,
            &self.game_version,
            &self.author,
            &self.patch_version,
        ] {
            if field.chars().count() > 128
                || field.chars().any(char::is_control)
                || field.contains(['\\', '\u{2028}', '\u{2029}', '\u{202e}'])
                || field.starts_with('/')
                || field.contains(":/")
            {
                return Err("游戏名、版本和作者各限 128 字，请勿填写路径或控制字符。".into());
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub metadata: Metadata,
    pub status: String,
    pub matched: usize,
    pub total: usize,
    pub translations: usize,
    pub terms: usize,
    pub digest: String,
}

#[derive(Debug)]
pub struct Imported {
    pub lookups: std::collections::BTreeSet<String>,
    pub preview: Preview,
    pub translations: BTreeMap<String, String>,
    pub terms: Vec<Term>,
}

pub struct Source<'a> {
    pub fingerprint: &'a str,
    pub entries: &'a [Entry],
    pub unique: &'a [usize],
    pub stamps: &'a [String],
}

impl<'a> Source<'a> {
    fn rows(&self) -> Result<impl Iterator<Item = (&'a Entry, &'a str)>, String> {
        if !is_digest(self.fingerprint)
            || self.unique.is_empty()
            || self.unique.len() > MAX_ROWS
            || self.unique.len() != self.stamps.len()
            || self.unique.iter().any(|&i| i >= self.entries.len())
        {
            return Err(INCOMPLETE.into());
        }
        let entries = self.entries;
        Ok(self
            .unique
            .iter()
            .zip(self.stamps)
            .map(move |(&i, stamp)| (&entries[i], stamp.as_str())))
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Manifest {
    format: u32,
    language: String,
    metadata: Metadata,
    fingerprint: String,
    translations: usize,
    translations_sha256: String,
    terms_sha256: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Row<'a> {
    key: &'a str,
    stamp: &'a str,
    story: bool,
    // A request to re-evaluate an eligible template, never a script override.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    lookup: bool,
    // Explicit null means the translation was intentionally left unchanged.
    #[serde(deserialize_with = "Deserialize::deserialize")]
    target: Option<Cow<'a, str>>,
}

fn is_story(e: &Entry) -> bool {
    matches!(e.kind, Kind::Narration | Kind::Dialogue)
}

fn is_stamp(value: &str) -> bool {
    value
        .strip_prefix("text:")
        .or_else(|| value.strip_prefix("ui:"))
        .is_some_and(is_digest)
}

pub fn write_patch(
    path: &Path,
    metadata: &Metadata,
    source: &Source<'_>,
    translations: &BTreeMap<String, String>,
    terms: &[Term],
) -> Result<(), String> {
    write_patch_with_lookups(
        path,
        metadata,
        source,
        translations,
        terms,
        &Default::default(),
    )
}
pub fn write_patch_with_lookups(
    path: &Path,
    metadata: &Metadata,
    source: &Source<'_>,
    translations: &BTreeMap<String, String>,
    terms: &[Term],
    plan: &droplingo_core::LookupPlan,
) -> Result<(), String> {
    metadata.check()?;
    check_terms(terms)?;
    if source.unique.len() != translations.len() {
        return Err(INCOMPLETE.into());
    }
    let mut rows = Vec::new();
    for (e, stamp) in source.rows()? {
        let target = translations.get(&e.source).ok_or(INCOMPLETE)?;
        validate(&e.source, target)?;
        if !is_stamp(stamp) {
            return Err(INCOMPLETE.into());
        }
        let row = Row {
            key: &digest(e.source.as_bytes()),
            stamp,
            story: is_story(e),
            lookup: plan.contains(&e.source),
            target: (e.source != *target).then_some(Cow::Borrowed(target)),
        };
        let start = rows.len();
        serde_json::to_writer(&mut rows, &row).map_err(|_| INVALID)?;
        rows.push(b'\n');
        if rows.len() - start > MAX_LINE {
            return Err("单条译文超过补丁包大小限制。".into());
        }
    }
    let terms = if terms.is_empty() {
        Vec::new()
    } else {
        serde_json::to_vec(terms).map_err(|_| INVALID)?
    };
    let manifest = Manifest {
        format: 1,
        language: "zh-CN".into(),
        metadata: metadata.clone(),
        fingerprint: source.fingerprint.into(),
        translations: translations.len(),
        translations_sha256: digest(&rows),
        terms_sha256: (!terms.is_empty()).then(|| digest(&terms)),
    };
    let manifest = serde_json::to_vec_pretty(&manifest).map_err(|_| INVALID)?;
    archive::write(path, &manifest, &rows, &terms)
}

pub fn inspect(path: &Path) -> Result<Metadata, String> {
    Ok(load(path, None, "")?.preview.metadata)
}

pub fn read_patch(
    path: &Path,
    source: &Source<'_>,
    game_version: &str,
) -> Result<Imported, String> {
    let mut imported = load(path, Some(source), game_version)?;
    // A preview authorizes this immutable file on this scan and version only.
    let binding = format!(
        "{}\n{}\n{}",
        imported.preview.digest, source.fingerprint, game_version
    );
    imported.preview.digest = digest(binding.as_bytes());
    Ok(imported)
}

fn load(path: &Path, source: Option<&Source<'_>>, game_version: &str) -> Result<Imported, String> {
    let data = archive::read(path)?;
    let manifest: Manifest = serde_json::from_slice(&data.manifest).map_err(|_| INVALID)?;
    manifest.metadata.check()?;
    if manifest.format != 1
        || manifest.language != "zh-CN"
        || !is_digest(&manifest.fingerprint)
        || !(1..=MAX_ROWS).contains(&manifest.translations)
    {
        return Err(INVALID.into());
    }
    if manifest.translations_sha256 != digest(&data.rows)
        || manifest.terms_sha256 != data.terms.as_deref().map(digest)
    {
        return Err("补丁包内容校验失败，请重新获取完整补丁。".into());
    }
    let terms: Vec<Term> = match data.terms {
        Some(bytes) => serde_json::from_slice(&bytes).map_err(|_| INVALID)?,
        None => Vec::new(),
    };
    check_terms(&terms)?;
    let mut local = HashMap::new();
    let mut local_story = 0;
    if let Some(s) = source {
        for (e, stamp) in s.rows()? {
            local_story += usize::from(is_story(e));
            local.insert(digest(e.source.as_bytes()), (e, stamp));
        }
    }
    let mut seen = HashSet::new();
    let mut translations = BTreeMap::new();
    let mut lookups = std::collections::BTreeSet::new();
    let (mut story, mut shared, mut stable) = (0usize, 0usize, 0usize);
    for line in data.rows.split_inclusive(|&b| b == b'\n') {
        if line.len() > MAX_LINE || seen.len() >= manifest.translations {
            return Err(INVALID.into());
        }
        let row: Row = serde_json::from_slice(line).map_err(|_| INVALID)?;
        if !is_digest(row.key)
            || !is_stamp(row.stamp)
            || !seen.insert(row.key)
            || row.target.as_ref().is_some_and(|t| t.trim().is_empty())
        {
            return Err(INVALID.into());
        }
        story += usize::from(row.story);
        let Some(&(e, stamp)) = local.get(row.key) else {
            continue;
        };
        let same_story = row.story && is_story(e);
        shared += usize::from(same_story);
        let target = row.target.unwrap_or(Cow::Borrowed(&e.source));
        validate(&e.source, &target).map_err(|e| format!("补丁包译文未通过结构检查。{e}"))?;
        if row.stamp == stamp && row.story == is_story(e) {
            stable += usize::from(same_story);
            if row.lookup {
                lookups.insert(e.source.clone());
            }
            translations.insert(e.source.clone(), target.into_owned());
        }
    }
    if seen.len() != manifest.translations {
        return Err(INVALID.into());
    }
    let matched = translations.len();
    let total = local.len();
    let mut status = "partial";
    if let Some(s) = source {
        let same_scan = manifest.fingerprint == s.fingerprint;
        let complete = matched == total && matched == manifest.translations;
        // Names and directories are user-editable. A different scan needs
        // substantial story overlap and at least one unchanged story context.
        if !same_scan && (shared < 2 || shared * 2 < story.min(local_story) || stable == 0) {
            return Err(WRONG_GAME.into());
        }
        if same_scan && !complete {
            return Err(INVALID.into());
        }
        let version = manifest.metadata.game_version.trim();
        let differs = !version.is_empty()
            && !game_version.trim().is_empty()
            && version != game_version.trim();
        if complete {
            status = if same_scan && !differs {
                "exact"
            } else {
                "version"
            };
        }
    }
    Ok(Imported {
        lookups,
        preview: Preview {
            metadata: manifest.metadata,
            status: status.into(),
            matched,
            total,
            translations: manifest.translations,
            terms: terms.len(),
            digest: data.digest,
        },
        translations,
        terms,
    })
}

#[cfg(test)]
mod tests;
