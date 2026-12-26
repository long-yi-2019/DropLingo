// GPL-3.0-only. Additional permission for patch output: see PATCH-EXCEPTION.txt at the repository root.
//! Publish only complete, validated language tables. Keep source scripts untouched.
use crate::{
    fonts::{self, FontSettings, PORTABLE_FONT},
    game::{io_error, linked},
    Game,
};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

// The source-only notice cannot become part of the script. Legacy patches
// are recognized by their exact template bytes as well as their checksum.
fn patch_template(source: &'static str) -> &'static str {
    source
        .strip_prefix("# GPL-3.0-only. Additional permission for patch output: see PATCH-EXCEPTION.txt at the repository root.\n")
        .expect("missing patch template license notice")
}

pub(crate) const NAME: &str = "zz_droplingo.rpy";
pub(crate) const COMPILED: &str = "zz_droplingo.rpyc";
const PREFIX: &str = "# DropLingo v1 sha256=";
const FONTS: &str = "# DropLingo fonts ";
const STRINGS: &str = "translate None strings:\n";
// Write only to the original-language table. Changing config.language would
// persist our language in player preferences even after uninstall.
const LANGUAGE: &str = "None";

/// A validated content fingerprint, not a timestamp or just a file-presence flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PatchRevision(sha2::digest::Output<Sha256>);

impl PatchRevision {
    fn of(body: &str) -> Self {
        Self(Sha256::digest(body.as_bytes()))
    }
    fn header(self) -> String {
        format!("{PREFIX}{:x}", self.0)
    }
    pub fn id(self) -> String {
        format!("{:x}", self.0)
    }
}

#[derive(Debug)]
pub struct ParsedPatch {
    pub lookups: BTreeSet<String>,
    pub translations: BTreeMap<String, String>,
    pub settings: FontSettings,
    pub revision: PatchRevision,
}

fn regular(path: &Path) -> Result<bool, String> {
    match path.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(io_error(path, e)),
        Ok(m) if m.is_file() && !linked(&m) => Ok(true),
        Ok(_) => Err(format!("拒绝操作链接或非普通文件 {}", path.display())),
    }
}

/// Ren'Py accepts either .rpy or _ren.py for each loose script stem, never
/// both. This check must not prevent removal of our own conflicting patch.
pub(crate) fn check_alternate_source(dir: &Path) -> Result<(), String> {
    const ALTERNATE: &str = "zz_droplingo_ren.py";
    if regular(&dir.join(ALTERNATE))? {
        return Err(format!(
            "{ALTERNATE} 与汉化补丁 {NAME} 冲突，已保留原文件。"
        ));
    }
    Ok(())
}

fn checked_patch(dir: &Path) -> Result<Option<ParsedPatch>, String> {
    let source = dir.join(NAME);
    let compiled = dir.join(COMPILED);
    let has_compiled = regular(&compiled)?;
    if !regular(&source)? {
        return if has_compiled {
            Err(format!("发现孤立的 {COMPILED}，已保留原文件。"))
        } else {
            Ok(None)
        };
    }
    let data = fs::read_to_string(&source).map_err(|e| io_error(&source, e))?;
    let patch = parse_patch(&data)?;
    if has_compiled {
        // 7.8.7 uses the source bytes alone. 8.6.2 appends a version stamp.
        // A different engine format is left untouched. Never deserialize it.
        let mut stamp = md5::Context::new();
        stamp.consume(data.as_bytes());
        let legacy = stamp.clone().finalize().0;
        stamp.consume(b"_2026-08-05");
        let mut f = File::open(&compiled).map_err(|e| io_error(&compiled, e))?;
        let mut header = [0; 10];
        let mut footer = [0; 16];
        if f.read_exact(&mut header).is_err()
            || &header != b"RENPY RPC2"
            || f.seek(SeekFrom::End(-16)).is_err()
            || f.read_exact(&mut footer).is_err()
            || (footer != stamp.finalize().0 && footer != legacy)
        {
            return Err(format!("无法确认 {COMPILED} 的归属，已保留原文件。"));
        }
    }
    Ok(Some(patch))
}

/// JSON string syntax escapes quotes, slashes and newlines as accepted by
/// Ren'Py's old/new literal parser. Never interpolate model output as script.
fn literal(value: &str) -> String {
    serde_json::to_string(value).expect("serializing a string to JSON cannot fail")
}

// Ren'Py collapses runs of spaces in a translation literal *before* it
// decodes escapes. Python expressions retain them. Keep both keys distinct.
fn translation_literal(value: &str) -> String {
    let text = literal(value);
    if !text.contains("  ") {
        return text;
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while let Some((head, run)) = rest.split_once("  ") {
        let next = run.trim_start_matches(' ');
        out.push_str(head);
        for _ in 0..(2 + run.len() - next.len()) {
            out.push_str("\\u0020");
        }
        rest = next;
    }
    out.push_str(rest);
    out
}

fn legacy_styles(font: Option<&str>) -> String {
    let mut script = String::new();
    if let Some(font) = font {
        for style in [
            "default",
            "say_dialogue",
            "say_label",
            "button_text",
            "choice_button_text",
        ] {
            script.push_str(&format!(
                "translate {LANGUAGE} style {style}:\n    font {}\n\n",
                literal(font)
            ));
        }
    }
    script
}

fn make_script(
    translations: &BTreeMap<String, String>,
    script: String,
) -> Result<(String, PatchRevision), String> {
    write_script(translations, script, &LookupPlan::default())
}
const LOOKUP: &str = "    # DropLingo lookup-v1";
/// The model and the webview supply neither lookup flags nor replacement code.
/// Re-derive the authorized keys from this scan and these specific base rows.
#[derive(Default)]
pub struct LookupPlan(BTreeMap<String, String>);
impl LookupPlan {
    pub fn for_scan(
        report: &crate::extract::flow::Report,
        rows: &BTreeMap<String, String>,
        requested: Option<&BTreeSet<String>>,
    ) -> Self {
        let mut plan = Self::default();
        for key in report.approved(rows) {
            if requested.is_none_or(|set| set.contains(&key)) {
                plan.0.insert(key.clone(), rows[&key].clone());
            }
        }
        plan
    }
    pub fn contains(&self, key: &str) -> bool {
        self.0.contains_key(key)
    }
    pub fn count(&self) -> usize {
        self.0.len()
    }
}
fn write_script(
    translations: &BTreeMap<String, String>,
    mut script: String,
    plan: &LookupPlan,
) -> Result<(String, PatchRevision), String> {
    if translations.is_empty() {
        return Err("没有有效的译文。".into());
    }
    script.push_str(STRINGS);
    for (source, target) in translations {
        crate::validate(source, target)?;
        let rendered;
        let target = if plan.0.get(source) == Some(target) {
            rendered = crate::extract::flow::state::decorate(source, target)
                .ok_or("变量查找修复已失效。")?;
            script.push_str(LOOKUP);
            &rendered
        } else {
            target
        };
        script.push_str(&format!(
            "\n    old {}\n    new {}\n",
            translation_literal(source),
            translation_literal(target)
        ));
    }
    let revision = PatchRevision::of(&script);
    Ok((format!("{}\n{script}", revision.header()), revision))
}

// Keep the resolved bundled path alongside the symbolic choices. Old backups
// must still be readable after moving DropLingo or deleting a custom font.
fn styled_header(
    settings: &FontSettings,
    bundled: Option<&str>,
    recovery: bool,
) -> Result<String, String> {
    settings.validate()?;
    let uses_bundle = settings.styles().iter().any(|s| s.font == "bundled");
    if uses_bundle != bundled.is_some() {
        return Err("补丁字体记录不完整。".into());
    }
    if let Some(path) = bundled {
        if path != PORTABLE_FONT && !fonts::local_path(path)?.ends_with("NotoSansSC-Regular.otf") {
            return Err("补丁中的随包字体路径不正确。".into());
        }
    }
    let metadata = serde_json::to_string(&(settings, bundled)).map_err(|e| e.to_string())?;
    let mut script = format!("{FONTS}{metadata}\n");
    let mut selected = Vec::new();
    let mut interface = String::new();
    for (style, choice) in [
        ("say_dialogue", &settings.dialogue),
        ("say_label", &settings.name),
        ("choice_button_text", &settings.choice),
        ("button_text", &settings.interface),
        ("gui_text", &settings.interface),
        ("default", &settings.interface),
    ] {
        let font = match choice.font.as_str() {
            "bundled" => bundled,
            "original" => None,
            path => Some(path),
        };
        // Capture inherited values before changing the interface's base
        // styles. Otherwise a 100% dialogue can inherit the scaled default.
        let child = matches!(style, "say_dialogue" | "say_label" | "choice_button_text");
        let keep_font = child && settings.interface.font != "original";
        let keep_size = child && settings.interface.scale != 100;
        if font.is_none() && choice.scale == 100 && !keep_font && !keep_size {
            continue;
        }
        script.push_str(&format!("translate {LANGUAGE} style {style}:\n"));
        if let Some(path) = font {
            let mut path = path.replace('\\', "/");
            // Ren'Py interprets the first @ as the collection index separator.
            if path.contains('@') {
                path.insert_str(0, "0@");
            }
            if style == "default" {
                interface = path.clone();
            }
            if !selected.contains(&path) {
                selected.push(path.clone());
            }
            script.push_str(&format!("    font {}\n", literal(&path)));
        } else if keep_font {
            script.push_str(&format!("    font (style.{style}.font)\n"));
        }
        if choice.scale != 100 {
            script.push_str(&format!(
                "    size (max(1, int(style.{style}.size * {} / 100.0 + 0.5)))\n",
                choice.scale
            ));
        } else if keep_size {
            script.push_str(&format!("    size (style.{style}.size)\n"));
        }
        script.push('\n');
    }
    if recovery {
        if !selected.is_empty() {
            // Data is a fixed-length JSON array of strings and string lists.
            // The path allowlist rejects control characters and backslashes
            // are normalized before quoting. No game expression is embedded.
            let data = serde_json::to_string(&(selected, &settings.fallback, interface))
                .map_err(|e| e.to_string())?;
            script.push_str(
                &patch_template(include_str!("replace_fonts.rpy.in"))
                    .replace("__DL_FONTS__", &data),
            );
            script.push('\n');
        }
        script.push_str(patch_template(include_str!("common_ui.rpy.in")));
        script.push('\n');
    }
    Ok(script)
}

pub fn portable_patch(
    translations: &BTreeMap<String, String>,
    settings: &FontSettings,
) -> Result<String, String> {
    portable_with_lookups(translations, settings, &LookupPlan::default())
}
pub fn portable_with_lookups(
    translations: &BTreeMap<String, String>,
    settings: &FontSettings,
    plan: &LookupPlan,
) -> Result<String, String> {
    let mut bundled = None;
    for style in settings.styles() {
        match style.font.as_str() {
            "bundled" => bundled = Some(PORTABLE_FONT),
            "original" => (),
            _ => return Err("独立补丁仅支持随包开源字体或游戏原字体。".into()),
        }
    }
    write_script(translations, styled_header(settings, bundled, true)?, plan).map(|(s, _)| s)
}

/// Read only the two fixed templates. A valid checksum alone cannot authorize
/// executable content. Parsing neither opens font paths nor executes Ren'Py.
pub fn parse_patch(contents: &str) -> Result<ParsedPatch, String> {
    parse_template(contents).ok_or_else(|| {
        format!("{NAME} 由其他程序创建或已手动修改，已停止操作。请先备份并移走冲突文件。")
    })
}

fn parse_template(contents: &str) -> Option<ParsedPatch> {
    let (header, body) = contents.split_once('\n')?;
    let revision = PatchRevision::of(body);
    if header != revision.header() {
        return None;
    }
    let (styles, data) = body.split_once(STRINGS)?;
    let settings = if let Some(metadata) = styles.strip_prefix(FONTS) {
        let (settings, bundled): (FontSettings, Option<String>) =
            serde_json::from_str(metadata.split_once('\n')?.0).ok()?;
        if styles != styled_header(&settings, bundled.as_deref(), true).ok()?
            && (!settings.fallback.is_empty()
                || styles != styled_header(&settings, bundled.as_deref(), false).ok()?)
        {
            return None;
        }
        settings
    } else if styles.is_empty() {
        FontSettings::uniform("original")
    } else {
        let first = styles.lines().nth(1)?.strip_prefix("    font ")?;
        let path: String = serde_json::from_str(first).ok()?;
        if styles != legacy_styles(Some(&path)) {
            return None;
        }
        FontSettings::uniform(&path)
    };
    let mut translations = BTreeMap::new();
    let mut lookups = BTreeSet::new();
    let mut lines = data.strip_suffix('\n')?.split('\n');
    let read = |line: &str, prefix: &str| {
        let raw = line.strip_prefix(prefix)?;
        let value: String = serde_json::from_str(raw).ok()?;
        (raw == literal(&value) || raw == translation_literal(&value)).then_some(value)
    };
    while let Some(separator) = lines.next() {
        if !separator.is_empty() && separator != LOOKUP {
            return None;
        }
        let old = read(lines.next()?, "    old ")?;
        let new = read(lines.next()?, "    new ")?;
        if translations
            .last_key_value()
            .is_some_and(|(prev, _)| prev >= &old)
        {
            return None;
        }
        let new = if separator == LOOKUP {
            let plain = crate::extract::flow::state::undecorate(&old, &new)?;
            lookups.insert(old.clone());
            plain
        } else {
            new
        };
        crate::validate(&old, &new).ok()?;
        translations.insert(old, new);
    }
    (!translations.is_empty()).then_some(ParsedPatch {
        lookups,
        translations,
        settings,
        revision,
    })
}

pub fn chinese_font() -> Option<String> {
    let root = PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts");
    ["msyh.ttc", "simhei.ttf", "simsun.ttc"]
        .iter()
        .map(|file| root.join(file))
        .find(|p| p.is_file())
        .map(|p| p.to_string_lossy().replace('\\', "/"))
}

// A first install must not overwrite a late-arriving file. Windows hard links
// require a supporting volume and privileges that a normal player may lack.
#[cfg(windows)]
fn publish_new(stage: &Path, path: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileW;
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let (from, to) = (wide(stage), wide(path));
    // SAFETY: both buffers are NUL-terminated, and remain valid for the call.
    if unsafe { MoveFileW(from.as_ptr(), to.as_ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(windows))]
fn publish_new(stage: &Path, path: &Path) -> io::Result<()> {
    fs::hard_link(stage, path)?;
    let _ = fs::remove_file(stage);
    Ok(())
}

impl Game {
    pub fn installed(&self) -> Result<bool, String> {
        Ok(self.patch_revision()?.is_some())
    }

    pub fn patch_revision(&self) -> Result<Option<PatchRevision>, String> {
        Ok(checked_patch(&self.dir)?.map(|patch| patch.revision))
    }

    pub fn read_patch(&self) -> Result<ParsedPatch, String> {
        checked_patch(&self.dir)?.ok_or_else(|| "该目录没有 DropLingo 补丁。".into())
    }

    fn reserve_stage(&self) -> Result<(PathBuf, File), String> {
        let stage = self.dir.join(".droplingo-install.tmp");
        let file = File::create_new(&stage).map_err(|e| match e.kind() {
            io::ErrorKind::AlreadyExists => format!(
                "暂存文件已存在，请确认其他汉化任务已结束并检查 {}",
                stage.display()
            ),
            _ => format!("无法写入游戏目录，请检查写权限。{}", io_error(&stage, e)),
        })?;
        Ok((stage, file))
    }

    fn verify_revision(&self, expected: Option<PatchRevision>) -> Result<(), String> {
        if self.patch_revision()? != expected {
            return Err("补丁已更新或移除，请重新选择游戏进行扫描。".into());
        }
        if expected.is_some() {
            for name in [NAME, COMPILED] {
                let path = self.dir.join(name);
                match path.symlink_metadata() {
                    Ok(m) if m.permissions().readonly() => {
                        return Err(format!("{name} 为只读文件，请检查写权限。"))
                    }
                    Ok(_) => (),
                    Err(e) if name == COMPILED && e.kind() == io::ErrorKind::NotFound => (),
                    Err(e) => return Err(io_error(&path, e)),
                }
            }
        }
        Ok(())
    }

    /// Use the same exclusive reservation as publishing. Never hold it during
    /// a model call, and never remove another process's preexisting file.
    fn with_reservation(
        &self,
        expected: Option<PatchRevision>,
        action: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        let (stage, file) = self.reserve_stage()?;
        drop(file);
        let result = self.verify_revision(expected).and_then(|_| action());
        let release = fs::remove_file(&stage).map_err(|e| io_error(&stage, e));
        result.and(release)
    }

    pub fn preflight(&self, expected: Option<PatchRevision>) -> Result<(), String> {
        self.with_reservation(expected, || check_alternate_source(&self.dir))
    }

    /// Exercise the real serializer and parser with identity translations.
    /// No executable file or translated string is written to the game.
    pub fn preview_patch(
        &self,
        entries: &[crate::Entry],
        stop: &dyn Fn() -> bool,
    ) -> Result<u64, String> {
        let mut rows = BTreeMap::new();
        for (i, e) in entries.iter().enumerate() {
            if i % 256 == 0 && stop() {
                return Err(crate::SCAN_CANCELLED.into());
            }
            if rows.contains_key(&e.source) {
                continue;
            }
            crate::validate(&e.source, &e.source)
                .map_err(|why| format!("{} 第 {} 行无法生成补丁。{why}", e.file, e.line))?;
            rows.insert(e.source.clone(), e.source.clone());
        }
        let text = portable_patch(&rows, &FontSettings::uniform("original"))?;
        if stop() {
            return Err(crate::SCAN_CANCELLED.into());
        }
        if parse_patch(&text)?.translations != rows {
            return Err("模拟补丁读回结果与原文不一致。".into());
        }
        Ok(text.len() as u64)
    }

    /// Conservative planning allowance for a staged patch and its compiled
    /// copy. Actual translation lengths and free space can still change.
    pub fn check_patch_space(&self, preview_bytes: u64) -> Result<u64, String> {
        let required = preview_bytes.saturating_mul(3).saturating_add(1 << 20);
        Self::check_space(&self.dir, required)?;
        Ok(required)
    }

    pub fn check_space(path: &Path, required: u64) -> Result<(), String> {
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
            let mut dir = path;
            while !dir.is_dir() {
                dir = dir.parent().ok_or("无法定位磁盘目录。")?;
            }
            let wide = dir.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
            let mut available = 0;
            // SAFETY: directory is NUL terminated, and the only requested
            // output is backed by a live u64 for this synchronous call.
            if unsafe {
                GetDiskFreeSpaceExW(
                    wide.as_ptr(),
                    &mut available,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            } == 0
            {
                return Err(format!(
                    "无法检查可用空间。{}",
                    io_error(dir, io::Error::last_os_error())
                ));
            }
            if available < required {
                return Err(format!(
                    "{} 可用空间不足，预计需预留 {} MiB，当前可用 {} MiB。",
                    dir.display(),
                    required.div_ceil(1 << 20),
                    available >> 20
                ));
            }
        }
        #[cfg(not(windows))]
        let _ = (path, required);
        Ok(())
    }

    pub fn install(
        &self,
        translations: &BTreeMap<String, String>,
        font: Option<&str>,
    ) -> Result<PathBuf, String> {
        let expected = self.patch_revision()?;
        self.publish_checked(make_script(translations, legacy_styles(font))?, expected)
            .map(|(path, _)| path)
    }

    pub fn install_checked(
        &self,
        translations: &BTreeMap<String, String>,
        font: Option<&str>,
        expected: Option<PatchRevision>,
    ) -> Result<(PathBuf, PatchRevision), String> {
        let fallback = if font.is_some() {
            self.scan()?.details.font_fallbacks
        } else {
            vec![]
        };
        self.install_with_fonts(translations, font, &fallback, expected)
    }

    pub fn install_with_fonts(
        &self,
        translations: &BTreeMap<String, String>,
        font: Option<&str>,
        fallback: &[String],
        expected: Option<PatchRevision>,
    ) -> Result<(PathBuf, PatchRevision), String> {
        let mut settings = FontSettings::uniform(font.unwrap_or("original"));
        if settings.interface.font != "original" {
            settings.fallback = fallback.to_vec();
        }
        self.install_styled_checked(translations, &settings, expected)
    }

    pub fn install_styled_checked(
        &self,
        translations: &BTreeMap<String, String>,
        settings: &FontSettings,
        expected: Option<PatchRevision>,
    ) -> Result<(PathBuf, PatchRevision), String> {
        self.install_with_lookups(translations, settings, expected, &LookupPlan::default())
    }
    pub fn install_with_lookups(
        &self,
        translations: &BTreeMap<String, String>,
        settings: &FontSettings,
        expected: Option<PatchRevision>,
        plan: &LookupPlan,
    ) -> Result<(PathBuf, PatchRevision), String> {
        settings.validate()?;
        for font in settings.selected() {
            fonts::inspect_font(font)?;
        }
        let bundled = if settings.styles().iter().any(|s| s.font == "bundled") {
            Some(fonts::bundled_font()?.to_string_lossy().replace('\\', "/"))
        } else {
            None
        };
        let script = styled_header(settings, bundled.as_deref(), true)?;
        self.publish_checked(write_script(translations, script, plan)?, expected)
    }

    fn publish_checked(
        &self,
        (contents, revision): (String, PatchRevision),
        expected: Option<PatchRevision>,
    ) -> Result<(PathBuf, PatchRevision), String> {
        let path = self.dir.join(NAME);
        let (stage, mut file) = self.reserve_stage()?;
        let result = (|| {
            file.write_all(contents.as_bytes())
                .and_then(|_| file.sync_all())
                .map_err(|e| io_error(&stage, e))?;
            drop(file);
            self.verify_revision(expected)?;
            check_alternate_source(&self.dir)?;
            if expected.is_some() {
                // The previous compiled cache belongs to the old source.
                // If publication fails, Ren'Py can regenerate it from that source.
                self.remove_compiled()?;
                fs::rename(&stage, &path).map_err(|e| io_error(&path, e))?;
            } else {
                // Never replace an unrelated file created after the check.
                publish_new(&stage, &path).map_err(|e| io_error(&path, e))?;
            }
            Ok((path, revision))
        })();
        // Successful publication already moved the stage. A new file with
        // that name might now belong to the next writer.
        if result.is_err() {
            let _ = fs::remove_file(&stage);
        }
        result
    }

    fn remove_compiled(&self) -> Result<(), String> {
        let compiled = self.dir.join(COMPILED);
        if regular(&compiled)? {
            fs::remove_file(&compiled).map_err(|e| io_error(&compiled, e))?;
        }
        Ok(())
    }

    pub fn uninstall(&self) -> Result<(), String> {
        let expected = self
            .patch_revision()?
            .ok_or("该目录没有 DropLingo 补丁。")?;
        self.uninstall_checked(expected)
    }

    pub fn uninstall_checked(&self, expected: PatchRevision) -> Result<(), String> {
        self.with_reservation(Some(expected), || {
            // A standalone .rpyc would still be loaded after removing the source.
            self.remove_compiled()?;
            let path = self.dir.join(NAME);
            fs::remove_file(&path).map_err(|e| io_error(&path, e))
        })
    }
}

#[cfg(test)]
mod lookup_tests {
    use super::*;
    #[test]
    fn lookup_marker_only_round_trips_exact_insertion() {
        let old = "[title]: [info]";
        let base = "[title]：[info]";
        let fix = "[title!t]：[info!t]";
        assert!(crate::validate(old, fix).is_err());
        let script = |marker: &str, target: &str| {
            let body = format!(
                "{STRINGS}{marker}\n    old {}\n    new {}\n",
                literal(old),
                literal(target)
            );
            format!("{}\n{body}", PatchRevision::of(&body).header())
        };
        let marker = "    # DropLingo lookup-v1";
        assert!(parse_patch(&script("", fix)).is_err());
        for bad in [
            base,
            "[title!t]：[info]",
            "[info!t]：[title!t]",
            "[title!t]：[other!t]",
            "[title!t]：[info!ti]",
            "[title!t] uses [info!t]",
        ] {
            assert!(parse_patch(&script(marker, bad)).is_err(), "{bad}");
        }
        let patch = parse_patch(&script(marker, fix)).unwrap();
        assert_eq!(patch.translations[old], base);
        assert!(patch.lookups.contains(old));
    }
}
