//! Locate and scan game scripts without ever launching the game.
mod inventory;
mod metadata;
mod precheck;

use crate::{extract, rpyc::Decompiler, Entry};
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

#[cfg(test)]
mod tests;

pub struct Game {
    pub(crate) dir: PathBuf,
}

#[derive(Default)]
pub struct Scan {
    pub native_chinese: crate::NativeChinese,
    pub details: metadata::Details,
    pub entries: Vec<Entry>,
    pub scenes: Vec<crate::Scene>,
    pub warnings: Vec<String>,
    pub archives: usize,
    pub compiled: usize,
    /// Total occurrences and unique source keys before preserving existing translations.
    pub occurrences: usize,
    pub original_unique: usize,
    /// New translatable keys found only by the visibility audit.
    pub supplemental: usize,
    /// Extra locations in the final scan, including reuse of previously known keys.
    pub supplemental_occurrences: usize,
    /// Visible expressions without a statically known literal, counted by location.
    pub uncertain: usize,
    pub flow: extract::flow::Report,
    /// Sorted, unique default-language keys shared with this game's own text.
    pub excluded: Vec<String>,
}

pub const SCAN_CANCELLED: &str = "已取消扫描。";

#[derive(Debug, Clone, Copy)]
pub struct ScanProgress {
    pub stage: &'static str,
    pub done: usize,
    pub total: usize,
}

pub(crate) fn linked(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_REPARSE_POINT includes junctions as well as symlinks.
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    meta.is_symlink()
}

pub(crate) fn io_error(path: &Path, err: io::Error) -> String {
    format!("{}  {err}", path.display())
}

impl Game {
    pub fn open(input: &Path) -> Result<Self, String> {
        let path = std::path::absolute(input).map_err(|e| io_error(input, e))?;
        let meta = path.symlink_metadata().map_err(|e| io_error(&path, e))?;
        if linked(&meta) {
            return Err("请直接选择原游戏路径，勿使用链接。".into());
        }
        let dir = if meta.is_dir() {
            if path.join("game").is_dir() {
                path.join("game")
            } else if path
                .file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case("game"))
            {
                path
            } else {
                return Err("目录中未找到 game 子目录。".into());
            }
        } else if meta.is_file()
            && path
                .extension()
                .is_some_and(|n| n.eq_ignore_ascii_case("exe"))
        {
            path.with_file_name("game")
        } else {
            return Err("请选择现有的游戏 EXE、项目目录或 game 目录。".into());
        };
        let meta = dir.symlink_metadata().map_err(|e| io_error(&dir, e))?;
        if !meta.is_dir() || linked(&meta) {
            return Err("game 必须是普通目录。".into());
        }
        Ok(Self { dir })
    }

    pub fn directory(&self) -> &Path {
        &self.dir
    }

    pub fn scan(&self) -> Result<Scan, String> {
        self.scan_with_progress(|_| {}, &|| false)
    }

    pub fn scan_with_progress(
        &self,
        mut progress: impl FnMut(ScanProgress),
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Scan, String> {
        let mut report = |stage, done, total| {
            progress(ScanProgress { stage, done, total });
            check_cancelled(cancelled)
        };
        report("archives", 0, 0)?;
        let mut result = Scan::default();
        let scripts = inventory::discover(
            &self.dir,
            &mut result,
            |done, total| report("archives", done, total),
            cancelled,
        )?;

        let total = scripts.len();
        report("scripts", 0, total)?;
        let mut decompiler = Decompiler::default();
        let mut failures = precheck::Failures::default();
        let mut notices = Vec::new();
        let mut sources = Vec::with_capacity(total);
        let mut raw_size = 0;
        let mut text_size = 0;
        for (i, script) in scripts.into_iter().enumerate() {
            check_cancelled(cancelled)?;
            let bytes = match script
                .packed
                .map(Ok)
                .unwrap_or_else(|| read_loose(&self.dir, &script.location))
            {
                Ok(bytes) => bytes,
                Err(error) => {
                    failures.add(error)?;
                    report("scripts", i + 1, total)?;
                    continue;
                }
            };
            account(&mut raw_size, bytes.len())?;
            let source = if script.compiled {
                let decoded = decompiler.decode(&bytes, cancelled);
                check_cancelled(cancelled)?;
                result.compiled += usize::from(!script.module);
                decoded.map(|data| {
                    if data.property_notices > 0 {
                        notices.push((script.location.clone(), data.property_notices));
                    }
                    data.source
                })
            } else {
                String::from_utf8(bytes).map_err(|_| "脚本不是有效的 UTF-8。".to_owned())
            };
            match source {
                Ok(source) => {
                    account(&mut text_size, source.len())?;
                    sources.push((script.location, script.in_tl, script.module, source));
                }
                Err(e) if e == SCAN_CANCELLED => return Err(e),
                Err(e) => failures.add(format!("{}  {e}", script.location))?,
            }
            report("scripts", i + 1, total)?;
        }
        drop(decompiler);

        let total = sources.len();
        report("extract", 0, total)?;
        let mut output = extract::Collector::new(cancelled);
        for (i, (location, in_tl, module, source)) in sources.into_iter().enumerate() {
            check_cancelled(cancelled)?;
            result.details.inspect(&location, in_tl, &source);
            if let Err(e) = output.scan(&location, &source, in_tl || module) {
                failures.add(e)?;
            }
            report("extract", i + 1, total)?;
        }
        if !notices.is_empty() {
            let permissive =
                !output.tables.property_override && precheck::permissive_engine(&self.dir);
            for (file, n) in notices {
                if permissive {
                    if result.warnings.len() < 100 {
                        result.warnings.push(format!(
                            "{file}  引擎允许 {n} 条界面属性冲突提示，已保留脚本。"
                        ));
                    } else if result.warnings.len() == 100 {
                        result.warnings.push("其余扫描提示已省略。".into());
                    }
                } else {
                    failures.add(format!("{file}  有 {n} 条属性冲突，无法确认引擎允许忽略。"))?;
                }
            }
        }
        failures.finish()?;
        result.details.inspect_fonts(&self.dir, cancelled)?;
        result.native_chinese = std::mem::take(&mut output.native).finish(
            &output.entries,
            result.native_chinese.has_font,
            cancelled,
        )?;
        result.details.chinese = result.native_chinese.status != "none";
        let tables = std::mem::take(&mut output.tables);
        let supplements = std::mem::take(&mut output.supplements);
        let data = std::mem::take(&mut output.data);
        (result.entries, result.scenes) = output.finish()?;
        result.flow = data.finish(
            &mut result.entries,
            &mut result.scenes,
            &tables.keys,
            cancelled,
        )?;
        result.uncertain = result.flow.partial + result.flow.unknown;
        if result.entries.is_empty() {
            return Err("在游戏脚本中没有识别到可翻译的静态文本。".into());
        }
        precheck::preserve(&mut result, &tables.keys, supplements, cancelled)?;
        if result.entries.is_empty() {
            return Err(format!(
                "{} 已声明 translate None strings，已覆盖全部原文，无需再次翻译。",
                tables.first.unwrap_or_default()
            ));
        }
        Ok(result)
    }
}

fn check_cancelled(cancelled: &dyn Fn() -> bool) -> Result<(), String> {
    if cancelled() {
        Err(SCAN_CANCELLED.into())
    } else {
        Ok(())
    }
}

fn account(total: &mut usize, len: usize) -> Result<(), String> {
    *total += len;
    if *total > 256 << 20 {
        return Err("脚本总大小超过 256 MiB，已停止扫描。".into());
    }
    Ok(())
}

// Only paths enumerated from the game directory reach the filesystem.
// Recheck each directory after enumeration, before opening a script or RPA.
fn checked_path(root: &Path, rel: &str) -> Result<PathBuf, String> {
    if rel.is_empty()
        || !Path::new(rel)
            .components()
            .all(|p| matches!(p, std::path::Component::Normal(_)))
    {
        return Err(format!("拒绝读取无效的游戏相对路径 {rel}"));
    }
    let path = root.join(rel);
    for dir in path.ancestors().skip(1).take_while(|d| d.starts_with(root)) {
        let meta = dir.symlink_metadata().map_err(|e| io_error(dir, e))?;
        if !meta.is_dir() || linked(&meta) {
            return Err(format!("{}  脚本目录已变更。", dir.display()));
        }
    }
    Ok(path)
}

fn read_loose(root: &Path, rel: &str) -> Result<Vec<u8>, String> {
    const LIMIT: u64 = 64 << 20;
    let path = checked_path(root, rel)?;
    let meta = path.symlink_metadata().map_err(|e| io_error(&path, e))?;
    if !meta.is_file() || linked(&meta) {
        return Err(format!("{rel}  脚本必须是普通文件。"));
    }
    if meta.len() > LIMIT {
        return Err(format!("{rel}  单个脚本超过 64 MiB。"));
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    fs::File::open(&path)
        .and_then(|file| file.take(LIMIT + 1).read_to_end(&mut bytes))
        .map_err(|e| io_error(&path, e))?;
    if bytes.len() as u64 != meta.len() {
        return Err(format!("{rel}  读取时脚本大小发生变化，请重新扫描。"));
    }
    Ok(bytes)
}
