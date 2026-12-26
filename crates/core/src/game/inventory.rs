//! Ren'Py 8.6.2 first de-duplicates full names (disk, then descending
//! archive stems), then groups scripts and modules separately by stem.
use super::{account, check_cancelled, checked_path, io_error, linked, Scan};
use crate::{archive::Archive, patch};
use icu_normalizer::ComposingNormalizer;
use std::{collections::BTreeMap, fs, path::Path};

pub(super) struct Script {
    pub location: String,
    pub compiled: bool,
    pub module: bool,
    pub in_tl: bool,
    pub packed: Option<Vec<u8>>,
}

#[derive(Default)]
struct Versions {
    stem: String,
    source: Option<Script>,
    compiled: Option<Script>,
}

#[derive(Default)]
struct Inventory {
    localized_font: bool,
    scripts: BTreeMap<(String, bool), Versions>,
    packed_size: usize,
    path_bytes: usize,
    warnings: Vec<String>,
}

fn patch_name(name: &str) -> bool {
    name.eq_ignore_ascii_case(patch::NAME) || name.eq_ignore_ascii_case(patch::COMPILED)
}

// Deep directory names and the archive prefix of each script can cost
// considerably more memory than the actual script data.
fn account_path(total: &mut usize, bytes: usize) -> Result<(), String> {
    *total += bytes;
    if *total > 64 << 20 {
        return Err("脚本和目录的路径累计超过 64 MiB。".into());
    }
    Ok(())
}

#[test]
fn bound_repeated_paths_as_well_as_script_data() {
    let mut inventory = Inventory {
        path_bytes: 64 << 20,
        ..Inventory::default()
    };
    let error = inventory.add("chapter/intro.rpy", None).unwrap_err();
    assert!(error.contains("路径"));
}

impl Inventory {
    fn warn(&mut self, message: String) {
        match self.warnings.len() {
            0..100 => self.warnings.push(message),
            100 => self.warnings.push("其余扫描提示已省略。".into()),
            _ => (),
        }
    }

    fn add(&mut self, name: &str, archive: Option<(&str, &mut Archive)>) -> Result<(), String> {
        let (stem, ext) = name.rsplit_once('.').unwrap();
        let compiled = ext.eq_ignore_ascii_case("rpyc") || ext.eq_ignore_ascii_case("rpymc");
        let module = ext.eq_ignore_ascii_case("rpym") || ext.eq_ignore_ascii_case("rpymc");
        let location = match &archive {
            Some((rel, _)) => format!("{rel}!{name}"),
            None => name.to_owned(),
        };
        // loader.py uses NFC(lowercase(path)) as a second lookup key.
        // Canonically equivalent but distinct spellings are not safe overrides.
        let key = ComposingNormalizer::new_nfc()
            .normalize(&stem.to_lowercase())
            .into_owned();
        let pair = self
            .scripts
            .entry((key, module))
            .or_insert_with(|| Versions {
                stem: stem.to_owned(),
                ..Versions::default()
            });
        if pair.stem != stem {
            let existing = pair
                .source
                .as_ref()
                .or(pair.compiled.as_ref())
                .map_or(&pair.stem, |script| &script.location);
            return Err(format!(
                "脚本路径存在大小写或 Unicode 规范化冲突，无法判定优先级。{existing} / {location}"
            ));
        }
        let slot = if compiled {
            &mut pair.compiled
        } else {
            &mut pair.source
        };
        if let Some(existing) = slot {
            if archive.is_none() || !existing.location.ends_with(ext) {
                return Err(format!(
                    "脚本扩展名存在大小写冲突。{} / {location}",
                    existing.location
                ));
            }
            let message = format!("{} 已覆盖 {location}", existing.location);
            self.warn(message);
            return Ok(());
        }

        account_path(&mut self.path_bytes, location.len())?;
        let packed = if let Some((_, archive)) = archive {
            let bytes = archive.read(name).map_err(|e| format!("{location}  {e}"))?;
            account(&mut self.packed_size, bytes.len())?;
            Some(bytes)
        } else {
            None
        };
        *slot = Some(Script {
            location,
            compiled,
            module,
            in_tl: name.split('/').any(|part| part.eq_ignore_ascii_case("tl")),
            packed,
        });
        if self.scripts.len() > 30_000 {
            return Err("游戏脚本超过 3 万个，已停止扫描。".into());
        }
        Ok(())
    }

    fn disk(&mut self, root: &Path, cancelled: &dyn Fn() -> bool) -> Result<Vec<String>, String> {
        let mut archives = vec![];
        let mut pending = vec![root.to_owned()];
        let mut count = 0;
        while let Some(dir) = pending.pop() {
            let meta = dir.symlink_metadata().map_err(|e| io_error(&dir, e))?;
            if linked(&meta) || !meta.is_dir() {
                return Err(format!("{}  游戏目录已变更。", dir.display()));
            }
            for entry in fs::read_dir(&dir).map_err(|e| io_error(&dir, e))? {
                check_cancelled(cancelled)?;
                count += 1;
                if count > 1_000_000 {
                    return Err("游戏目录超过 100 万个条目，已停止扫描。".into());
                }
                let entry = entry.map_err(|e| io_error(&dir, e))?;
                if entry.file_name().to_string_lossy().starts_with('.') {
                    continue;
                }
                let path = entry.path();
                let meta = path.symlink_metadata().map_err(|e| io_error(&path, e))?;
                let rel = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_str()
                    .ok_or_else(|| format!("文件名无效。{}", path.display()))?
                    .replace(std::path::MAIN_SEPARATOR, "/");
                if linked(&meta) {
                    self.warn(format!("已跳过链接 {rel}"));
                } else if meta.is_dir() {
                    if !matches!(rel.as_str(), "saves" | "cache") {
                        account_path(&mut self.path_bytes, path.as_os_str().len())?;
                        pending.push(path);
                    }
                } else if meta.is_file() && !patch_name(&rel) {
                    let Some((_, ext)) = rel.rsplit_once('.') else {
                        continue;
                    };
                    if crate::extract::native::localized_font(&rel) {
                        self.localized_font = true;
                    } else if ext.eq_ignore_ascii_case("rpa") {
                        archives.push(rel);
                        if archives.len() > 256 {
                            return Err("游戏归档超过 256 个，已停止扫描。".into());
                        }
                    } else if ["rpy", "rpyc", "rpym", "rpymc"]
                        .iter()
                        .any(|e| ext.eq_ignore_ascii_case(e))
                    {
                        self.add(&rel, None)?;
                    }
                }
            }
        }
        // Sort without extension. "patch-new" takes priority over "patch".
        archives.sort_unstable_by(|a, b| b[..b.len() - 4].cmp(&a[..a.len() - 4]));
        Ok(archives)
    }

    fn finish(self, result: &mut Scan) -> Result<Vec<Script>, String> {
        let mut scripts = vec![];
        for pair in self.scripts.into_values() {
            // Only a loose .rpyc can shadow the same archived .rpyc. A
            // loose .rpy alone leaves two different engine script records.
            match (pair.source, pair.compiled) {
                (Some(source), Some(compiled)) if compiled.packed.is_some() => {
                    return Err(format!(
                        "磁盘源码 {} 和归档脚本 {} 冲突，无法判定实际加载内容。",
                        source.location, compiled.location
                    ));
                }
                (Some(source), _) => scripts.push(source),
                (None, Some(compiled)) => scripts.push(compiled),
                (None, None) => unreachable!(),
            }
        }
        if scripts.iter().all(|s| s.in_tl || s.module) {
            return Err("未找到游戏脚本。请确认有散装 .rpy、.rpyc 或标准 .rpa 内的 .rpyc。".into());
        }
        result.warnings = self.warnings;
        result.native_chinese.has_font = self.localized_font;
        result.warnings.sort();
        Ok(scripts)
    }
}

pub(super) fn discover(
    root: &Path,
    result: &mut Scan,
    mut report: impl FnMut(usize, usize) -> Result<(), String>,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<Script>, String> {
    patch::check_alternate_source(root)?;
    let mut inventory = Inventory::default();
    let archives = inventory.disk(root, cancelled)?;
    result.archives = archives.len();
    let mut members = 0;
    if !archives.is_empty() {
        report(0, archives.len())?;
    }
    for (i, rel) in archives.iter().enumerate() {
        check_cancelled(cancelled)?;
        let mut archive =
            Archive::open(&checked_path(root, rel)?).map_err(|e| format!("{rel}  {e}"))?;
        // Drop each archive and its index before opening the next one.
        // Members are never mapped to filesystem paths.
        let mut names = vec![];
        for name in archive.names() {
            check_cancelled(cancelled)?;
            members += 1;
            if members > 1_000_000 {
                return Err("归档累计超过 100 万个条目，已停止扫描。".into());
            }
            if name.starts_with("cache/") || name.starts_with("saves/") {
                continue;
            }
            if patch_name(name) {
                return Err(format!("{rel}!{name} 与汉化补丁同名，已停止扫描。"));
            }
            // Ren'Py only loads compiled scripts from archives.
            inventory.localized_font |= crate::extract::native::localized_font(name);
            if crate::archive::script(name) {
                names.push(name.to_owned());
            }
        }
        for name in names {
            check_cancelled(cancelled)?;
            inventory.add(&name, Some((rel, &mut archive)))?;
        }
        report(i + 1, archives.len())?;
    }
    inventory.finish(result)
}
