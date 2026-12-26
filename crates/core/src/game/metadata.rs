//! Collect only static hints from the same script versions used by extraction.
use super::{check_cancelled, checked_path, linked};
use crate::fonts;
use std::{collections::BTreeSet, fs, io::Read, path::Path};

#[derive(Default)]
pub struct Details {
    pub title: String,
    pub version: String,
    pub chinese: bool,
    pub localized: bool,
    pub custom_fonts: bool,
    pub font_fallbacks: Vec<String>,
    pub unchecked_fonts: usize,
    font_names: BTreeSet<String>,
    pub loose: bool,
    pub packed: bool,
}

fn literal(value: &str) -> Option<String> {
    let value = value.trim();
    let value = value
        .strip_prefix("_(")
        .and_then(|s| s.strip_suffix(')'))
        .unwrap_or(value)
        .trim();
    let quote = value.chars().next()?;
    if !matches!(quote, '\'' | '"') {
        return None;
    }
    let text = value.strip_prefix(quote)?.strip_suffix(quote)?;
    if text.is_empty()
        || text.len() > 256
        || text.contains(quote)
        || text.contains(['\\', '/'])
        || text.chars().any(char::is_control)
    {
        return None;
    }
    Some(text.to_owned())
}

impl Details {
    fn font_name(&mut self, name: &str) {
        self.custom_fonts = true;
        if name.len() > 256 || self.font_names.len() >= fonts::MAX_REFERENCES {
            self.unchecked_fonts += 1;
        } else {
            self.font_names.insert(name.to_owned());
        }
    }

    // Only inspect explicit font arguments and inline tags, not arbitrary
    // font files shipped with the game. Do not evaluate any expressions.
    fn font_hints(&mut self, line: &str) {
        if !line.contains("font") {
            return;
        }
        let mut chars = line.char_indices();
        while let Some((start, ch)) = chars.next() {
            if ch == '#' {
                break;
            }
            if !matches!(ch, '"' | '\'' | '`') {
                continue;
            }
            let mut end = None;
            while let Some((pos, c)) = chars.next() {
                if c == '\\' {
                    chars.next();
                } else if c == ch {
                    end = Some(pos);
                    break;
                }
            }
            let Some(end) = end else {
                break;
            };
            let value = &line[start + 1..end];
            let lhs = line[..start].trim_end().trim_end_matches('=').trim_end();
            if lhs.ends_with("font") && !line[end + 1..].trim_start().starts_with(['+', '%']) {
                self.font_name(value);
            }
            for part in value.split("{font=").skip(1) {
                if let Some((name, _)) = part.split_once('}') {
                    self.font_name(name);
                }
            }
        }
    }

    pub(super) fn inspect_fonts(
        &mut self,
        root: &Path,
        stop: &dyn Fn() -> bool,
    ) -> Result<(), String> {
        let mut budget = 256 << 20;
        for name in std::mem::take(&mut self.font_names) {
            check_cancelled(stop)?;
            match check_face(root, &name, &mut budget) {
                Some(true) => self.font_fallbacks.push(name),
                Some(false) => (),
                None => self.unchecked_fonts += 1,
            }
        }
        Ok(())
    }

    pub fn inspect(&mut self, location: &str, in_tl: bool, script: &str) {
        self.packed |= location.contains('!');
        self.loose |= !location.contains('!');
        if in_tl {
            self.localized = true;
            self.chinese |= location.split(['/', '!', '\\']).any(is_chinese);
            return;
        }
        for line in script.lines() {
            let line = line.trim_start_matches('\u{feff}').trim_start();
            if line.starts_with('#') {
                continue;
            }
            self.font_hints(line);
            if let Some(Some(lang)) = line
                .strip_prefix("translate ")
                .map(|v| v.split_whitespace().next())
            {
                self.localized |= lang != "None";
                self.chinese |= is_chinese(lang);
            }
            if line.starts_with("font ") || line.starts_with("font\t") {
                self.custom_fonts = true;
            }
            let Some((key, value)) = line.strip_prefix("define ").and_then(|l| l.split_once('='))
            else {
                continue;
            };
            let to = match key.trim() {
                "config.name" => &mut self.title,
                "config.version" => &mut self.version,
                key if key.ends_with("_font") || key.ends_with(".font") => {
                    self.custom_fonts = true;
                    continue;
                }
                _ => continue,
            };
            if let Some(v) = literal(value) {
                *to = v;
            }
        }
    }
}

fn check_face(root: &Path, name: &str, budget: &mut u64) -> Option<bool> {
    if !fonts::valid_reference(name) {
        return None;
    }
    let lower = name.to_ascii_lowercase();
    if ["icon", "symbol", "dingbat", "awesome", "wingding", "emoji"]
        .iter()
        .any(|word| lower.contains(word))
    {
        return None;
    }
    let path = checked_path(root, name).ok()?;
    let path = match path.symlink_metadata() {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound && !name.contains('/') => {
            checked_path(root, &format!("fonts/{name}")).ok()?
        }
        _ => path,
    };
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || linked(&meta) || meta.len() > 64 << 20 || meta.len() > *budget {
        return None;
    }
    *budget -= meta.len();
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    fs::File::open(path)
        .ok()?
        .take(meta.len() + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 != meta.len() {
        return None;
    }
    fonts::needs_fallback(&bytes)
}

fn is_chinese(s: &str) -> bool {
    matches!(
        s.trim_end_matches(':').to_ascii_lowercase().as_str(),
        "chinese"
            | "schinese"
            | "tchinese"
            | "simplified_chinese"
            | "traditional_chinese"
            | "chinese_simplified"
            | "chinese_traditional"
            | "zh"
            | "zh_cn"
            | "zh_tw"
            | "zh_hans"
            | "zh_hant"
            | "zh-cn"
            | "zh-tw"
            | "cn"
            | "简体中文"
            | "繁體中文"
    )
}
