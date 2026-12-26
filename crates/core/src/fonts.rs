//! Desktop font choices are local references. Only the unmodified bundled
//! face and its license can be included in a portable patch.
use crate::game::{io_error, linked};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, HashSet},
    env, fs,
    io::Read,
    path::{Path, PathBuf},
};
use ttf_parser::{name_id, Face};

pub const PORTABLE_FONT: &str = "droplingo_fonts/NotoSansSC-Regular.otf";
pub const PORTABLE_LICENSE: &str = "droplingo_fonts/OFL.txt";
const MAX_BYTES: usize = 64 << 20;
const PROBE: &str = "简体中文对话选项游戏开始继续设置";

#[derive(Debug, Clone, Serialize)]
pub struct FontInfo {
    pub font: String,
    pub name: String,
    /// "system", "custom", "bundled", or "original".
    pub source: String,
    pub chinese: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct FontCheck {
    pub font: String,
    /// Up to 32 examples. The total counts distinct characters, not occurrences.
    pub missing: String,
    pub count: usize,
    pub recommended: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FontStyle {
    pub font: String,
    pub scale: u16,
}

impl Default for FontStyle {
    fn default() -> Self {
        Self {
            font: "bundled".into(),
            scale: 100,
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FontSettings {
    pub dialogue: FontStyle,
    pub name: FontStyle,
    pub choice: FontStyle,
    pub interface: FontStyle,
    /// Relative font names found by the current scan. Replaced from the
    /// current game on publish, never imported as arbitrary patch code.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fallback: Vec<String>,
}

impl FontSettings {
    pub fn uniform(font: &str) -> Self {
        let style = FontStyle {
            font: font.to_owned(),
            scale: 100,
        };
        Self {
            dialogue: style.clone(),
            name: style.clone(),
            choice: style.clone(),
            interface: style,
            fallback: vec![],
        }
    }

    pub fn styles(&self) -> [&FontStyle; 4] {
        [&self.dialogue, &self.name, &self.choice, &self.interface]
    }

    pub(crate) fn selected(&self) -> BTreeSet<&str> {
        self.styles()
            .into_iter()
            .map(|s| s.font.as_str())
            .filter(|font| *font != "original")
            .collect()
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.fallback.len() > MAX_REFERENCES
            || self.fallback.iter().any(|path| !valid_reference(path))
            || self.fallback.windows(2).any(|pair| pair[0] >= pair[1])
        {
            return Err("游戏字体回退记录无效。".into());
        }
        for style in self.styles() {
            if !(50..=200).contains(&style.scale) {
                return Err("字号比例应在 50% 到 200% 之间。".into());
            }
            if !matches!(style.font.as_str(), "original" | "bundled") {
                local_path(&style.font)?;
            }
        }
        Ok(())
    }
}

pub(crate) const MAX_REFERENCES: usize = 128;

/// A reference can only name a local game font. Do not follow system font
/// paths, UNC paths, Windows device aliases, collection selectors or links.
pub(crate) fn valid_reference(name: &str) -> bool {
    name.len() <= 256
        && name.split('/').all(|component| {
            let base = component
                .split('.')
                .next()
                .unwrap_or_default()
                .trim_end()
                .to_ascii_lowercase();
            !base.is_empty()
                && !matches!(base.as_str(), "con" | "nul" | "prn" | "aux")
                && !["com", "lpt"].iter().any(|prefix| {
                    base.strip_prefix(prefix).is_some_and(|suffix| {
                        suffix.chars().count() == 1 && suffix.starts_with(char::is_numeric)
                    })
                })
                && !component.ends_with(['.', ' '])
                && component
                    .chars()
                    .all(|c| c.is_alphanumeric() || " -_().".contains(c))
        })
        && name.rsplit_once('.').is_some_and(|(_, ext)| {
            matches!(ext.to_ascii_lowercase().as_str(), "ttf" | "otf" | "ttc")
        })
}

/// Test a deterministic CJK probe before translation. A symbol face is
/// never redirected, even if its file name looks like a text font.
pub(crate) fn needs_fallback(bytes: &[u8]) -> Option<bool> {
    let face = face(bytes).ok()?;
    if has_chinese(&face) {
        return Some(false);
    }
    let letters = ('a'..='z')
        .filter(|&c| covers(&face, c) || covers(&face, c.to_ascii_uppercase()))
        .count();
    (letters >= 16).then_some(true)
}

fn asset(name: &str) -> Result<PathBuf, String> {
    let exe = env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe.parent().ok_or("无法定位 DropLingo 所在目录。")?;
    asset_in(dir, name)
}

/// Resolve Cargo's normal executables, examples and test binaries relative
/// to their current checkout. Never bake the build machine's path into a CLI
/// or desktop release, or search unrelated ancestors for a replacement font.
fn development_root(dir: &Path) -> Option<&Path> {
    let profile = if dir.ends_with("deps") || dir.ends_with("examples") {
        dir.parent()?
    } else if dir.ends_with("out") {
        // Cargo can place tests in <profile>/build/<crate>/<hash>/out.
        let build = dir.ancestors().nth(3)?;
        if !build.ends_with("build") {
            return None;
        }
        build.parent()?
    } else {
        dir
    };
    if !profile.ends_with("debug") && !profile.ends_with("release") {
        return None;
    }
    let mut target = profile.parent()?;
    if !target.ends_with("target") {
        // Explicit --target builds insert a target triple before the profile.
        target = target.parent()?;
    }
    if !target.ends_with("target") {
        return None;
    }
    let mut root = target.parent()?;
    if root.ends_with("apps/desktop/src-tauri") {
        root = root.ancestors().nth(3)?;
    }
    (root.join("Cargo.toml").is_file() && root.join("crates/core/Cargo.toml").is_file())
        .then_some(root)
}

fn asset_in(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let local = dir.join("assets/fonts").join(name);
    if local.is_file() {
        return Ok(local);
    }
    let root = if dir.ends_with("cli") {
        dir.parent()
    } else {
        development_root(dir)
    };
    root.map(|p| p.join("assets/fonts").join(name))
        .filter(|p| p.is_file())
        .ok_or_else(|| format!("未找到随包字体文件 {name}，请重新解压完整的 DropLingo。"))
}

pub fn bundled_font() -> Result<PathBuf, String> {
    asset("NotoSansSC-Regular.otf")
}

pub fn bundled_license() -> Result<PathBuf, String> {
    asset("OFL.txt")
}

pub(crate) fn local_path(font: &str) -> Result<&Path, String> {
    let path = Path::new(font);
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    if !path.is_absolute()
        || font.starts_with("//")
        || font.starts_with(r"\\")
        || font.chars().any(|c| c.is_control() || c == '"')
        || font.chars().skip(2).any(|c| c == ':')
        || !matches!(ext.to_ascii_lowercase().as_str(), "ttf" | "otf" | "ttc")
    {
        return Err("请选择本机的 TTF、OTF 或 TTC 字体文件。".into());
    }
    Ok(path)
}

fn system_dirs() -> impl Iterator<Item = PathBuf> {
    [
        env::var_os("WINDIR").map(|p| PathBuf::from(p).join("Fonts")),
        env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("Microsoft/Windows/Fonts")),
    ]
    .into_iter()
    .flatten()
}

fn face(bytes: &[u8]) -> Result<Face<'_>, String> {
    // Ren'Py loads index zero unless a font collection index is specified.
    let face = Face::parse(bytes, 0).map_err(|_| "无法识别字体文件，可能已损坏。")?;
    if face.tables().cmap.is_none()
        || face.tables().hmtx.is_none()
        || (face.tables().glyf.is_none() && face.tables().cff.is_none())
    {
        return Err("字体缺少字符映射、字宽或字形数据。".into());
    }
    Ok(face)
}

fn read_font(font: &str) -> Result<Vec<u8>, String> {
    let path = match font {
        "bundled" => bundled_font()?,
        "original" => return Err("游戏原字体由游戏选择，无法在本机预览或检查。".into()),
        _ => local_path(font)?.to_owned(),
    };
    let meta = path.symlink_metadata().map_err(|e| io_error(&path, e))?;
    if !meta.is_file() || linked(&meta) || meta.len() > MAX_BYTES as u64 {
        return Err("字体必须是不超过 64 MiB 的本机普通文件。".into());
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    fs::File::open(&path)
        .and_then(|f| f.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes))
        .map_err(|e| io_error(&path, e))?;
    if bytes.len() as u64 != meta.len() {
        return Err("字体文件已变更，请重新选择。".into());
    }
    Ok(bytes)
}

pub fn preview_font(font: &str) -> Result<Vec<u8>, String> {
    let data = read_font(font)?;
    let first = face(&data)?;
    if data.starts_with(b"ttcf") {
        first_face(&first).ok_or_else(|| "无法读取字体集合中的首个字体。".into())
    } else {
        Ok(data)
    }
}

// WebView2's FontFace consumes one standalone SFNT. Copy the first face's
// tables into a bounded memory buffer; never write a converted font to disk.
// https://learn.microsoft.com/typography/opentype/spec/otff#calculating-checksums
fn first_face(face: &Face<'_>) -> Option<Vec<u8>> {
    let raw = face.raw_face();
    let start = u32::from_be_bytes(raw.data.get(12..16)?.try_into().ok()?) as usize;
    let dir_size = 12 + 16 * usize::from(raw.table_records.len());
    let mut result = raw.data.get(start..start.checked_add(dir_size)?)?.to_vec();
    let mut adjustment = None;
    for (i, record) in raw.table_records.into_iter().enumerate() {
        let offset = result.len();
        let pos = 12 + 16 * i + 8;
        let table = raw.table(record.tag)?;
        if table.len() > MAX_BYTES - offset {
            return None;
        }
        result[pos..pos + 4].copy_from_slice(&(offset as u32).to_be_bytes());
        result.extend_from_slice(table);
        result.resize(result.len().next_multiple_of(4), 0);
        if record.tag == ttf_parser::Tag::from_bytes(b"head") {
            result.get_mut(offset + 8..offset + 12)?.fill(0);
            adjustment = Some(offset + 8);
        }
    }
    let adjustment = adjustment?;
    let checksum = result
        .as_chunks::<4>()
        .0
        .iter()
        .fold(0xb1b0afbau32, |sum, block| {
            sum.wrapping_sub(u32::from_be_bytes(*block))
        });
    result[adjustment..adjustment + 4].copy_from_slice(&checksum.to_be_bytes());
    Some(result)
}

fn covers(face: &Face<'_>, ch: char) -> bool {
    face.glyph_index(ch)
        .is_some_and(|glyph| glyph.0 > 0 && glyph.0 < face.number_of_glyphs())
}

fn has_chinese(face: &Face<'_>) -> bool {
    PROBE.chars().all(|c| covers(face, c))
}

pub fn inspect_font(font: &str) -> Result<FontInfo, String> {
    if font == "original" {
        return Ok(FontInfo {
            font: font.into(),
            name: "游戏原字体".into(),
            source: font.into(),
            chinese: false,
        });
    }
    let bytes = read_font(font)?;
    let face = face(&bytes)?;
    let path = Path::new(font);
    let source = if font == "bundled" {
        "bundled"
    } else if system_dirs().any(|dir| path.parent() == Some(dir.as_path())) {
        "system"
    } else {
        "custom"
    };
    let name = face
        .names()
        .into_iter()
        .filter(|n| matches!(n.name_id, name_id::FULL_NAME | name_id::FAMILY) && n.is_unicode())
        // Prefer Simplified Chinese and then English. Use full names so weight
        // variants of one family remain distinguishable in the search results.
        .min_by_key(|n| {
            (
                match n.language_id {
                    0x0804 => 0,
                    0x0409 => 1,
                    _ => 2,
                },
                n.name_id != name_id::FULL_NAME,
            )
        })
        .and_then(|n| n.to_string())
        .filter(|name| !name.trim().is_empty() && !name.chars().any(char::is_control))
        .unwrap_or_else(|| {
            path.file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into()
        });
    Ok(FontInfo {
        font: font.into(),
        name,
        source: source.into(),
        chinese: has_chinese(&face),
    })
}

pub fn list_fonts() -> Vec<FontInfo> {
    let mut fonts: Vec<_> = inspect_font("bundled").into_iter().collect();
    for dir in system_dirs() {
        let Ok(files) = fs::read_dir(dir) else {
            continue;
        };
        for file in files.flatten() {
            let path = file.path();
            let Some(id) = path.to_str() else { continue };
            if let Ok(info) = inspect_font(&id.replace('\\', "/")) {
                fonts.push(info);
            }
        }
    }
    fonts.sort_by(|a, b| {
        (a.source != "bundled", !a.chinese, &a.name, &a.font).cmp(&(
            b.source != "bundled",
            !b.chinese,
            &b.name,
            &b.font,
        ))
    });
    fonts
}

fn visible_chars(text: &str) -> Vec<char> {
    let mut seen = HashSet::new();
    let mut chars = Vec::new();
    let mut include = |part: &str| {
        for c in part.chars() {
            if !c.is_whitespace()
                && !c.is_control()
                && !matches!(c,
                '\u{200b}'..='\u{200f}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{e0100}'..='\u{e01ef}')
                && seen.insert(c)
            {
                chars.push(c);
            }
        }
    };
    for line in text.lines() {
        let mut start = 0;
        for range in crate::control_ranges(line).unwrap_or_default() {
            include(&line[start..range.start]);
            if matches!(&line[range.clone()], "[[" | "{{" | "%%" | "\\" | "%") {
                include(&line[range.clone()]);
            }
            start = range.end;
        }
        include(&line[start..]);
    }
    chars
}

fn recommend(chars: &[char]) -> String {
    let candidates = system_dirs()
        .flat_map(|dir| {
            ["msyh.ttc", "simhei.ttf", "simsun.ttc"]
                .map(|name| dir.join(name).to_string_lossy().replace('\\', "/"))
        })
        .chain(["bundled".to_owned()]);
    recommend_from(chars, candidates)
}

fn recommend_from(chars: &[char], candidates: impl IntoIterator<Item = String>) -> String {
    let mut best = "original".to_string();
    let mut missing = usize::MAX;
    for id in candidates {
        let Ok(bytes) = read_font(&id) else { continue };
        let Ok(face) = face(&bytes) else { continue };
        if !has_chinese(&face) {
            continue;
        }
        let count = chars.iter().filter(|&&c| !covers(&face, c)).count();
        if count < missing {
            (best, missing) = (id, count);
            if missing == 0 {
                break;
            }
        }
    }
    best
}

pub fn recommend_font(text: &str) -> String {
    recommend(&visible_chars(text))
}

/// Conservative check of the current translation against each distinct
/// selected font. No claims about dynamic variables or game-provided faces.
pub fn check_fonts(settings: &FontSettings, text: &str) -> Result<Vec<FontCheck>, String> {
    settings.validate()?;
    let chars = visible_chars(text);
    let recommended = recommend(&chars);
    settings
        .selected()
        .into_iter()
        .map(|font| {
            let bytes = read_font(font)?;
            let face = face(&bytes)?;
            let missing: Vec<_> = chars
                .iter()
                .copied()
                .filter(|&c| !covers(&face, c))
                .collect();
            Ok(FontCheck {
                font: font.into(),
                missing: missing.iter().take(32).collect(),
                count: missing.len(),
                recommended: recommended.clone(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_assets_follow_relocated_binaries_and_cargo_outputs() {
        let root = env::temp_dir().join(format!("DropLingo assets {}", std::process::id()));
        fs::create_dir(&root).unwrap();
        for file in [
            "Cargo.toml",
            "crates/core/Cargo.toml",
            "assets/fonts/OFL.txt",
            "portable/assets/fonts/OFL.txt",
            "cli/assets/fonts/OFL.txt",
            "target/debug/assets/fonts/test.otf",
        ] {
            let path = root.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "fixture").unwrap();
        }

        for dir in ["cli", "target/debug"] {
            let name = if dir == "cli" { "OFL.txt" } else { "test.otf" };
            let local = root.join(dir);
            assert_eq!(
                asset_in(&local, name).unwrap(),
                local.join("assets/fonts").join(name)
            );
        }
        for dir in ["portable", "portable/cli"] {
            assert_eq!(
                asset_in(&root.join(dir), "OFL.txt").unwrap(),
                root.join("portable/assets/fonts/OFL.txt"),
                "{dir}"
            );
        }
        for dir in [
            "target/debug",
            "target/release/deps",
            "target/x86_64-pc-windows-gnu/release",
            "target/debug/build/droplingo/abc/out",
            "apps/desktop/src-tauri/target/release",
            "apps/desktop/src-tauri/target/debug/examples",
        ] {
            assert_eq!(
                asset_in(&root.join(dir), "OFL.txt").unwrap(),
                root.join("assets/fonts/OFL.txt"),
                "{dir}"
            );
        }
        for dir in ["other", "target/release/unpacked", "unrelated/target/debug"] {
            assert!(asset_in(&root.join(dir), "OFL.txt").is_err(), "{dir}");
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn offline_selection_ignores_missing_fonts_and_preserves_the_game_as_last_resort() {
        let chars = visible_chars("简体中文");
        let missing = std::env::temp_dir()
            .join("absent_droplingo_font.ttf")
            .to_string_lossy()
            .into_owned();
        assert_eq!(recommend_from(&chars, [missing.clone()]), "original");
        assert_eq!(
            recommend_from(&chars, [missing, "bundled".to_owned()]),
            "bundled"
        );
    }
}
