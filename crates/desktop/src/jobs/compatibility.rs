//! Offline checks. Read bounded static version hints; never import the game's Python.
use super::*;
use std::{fs, io::Read};
mod estimate;
pub use estimate::Estimate;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub native_chinese: droplingo_core::NativeChinese,
    pub occurrences: usize,
    pub supplemental: usize,
    pub supplemental_occurrences: usize,
    pub uncertain: usize,
    pub flow: droplingo_core::extract::flow::Report,
    pub translation_state: droplingo_core::extract::flow::state::Status,
    #[serde(skip)]
    pub font_fallbacks: Vec<String>,
    pub fallback_count: usize,
    pub unchecked_fonts: usize,
    pub unique: usize,
    pub excluded: Vec<String>,
    pub estimates: std::collections::BTreeMap<&'static str, Estimate>,
    #[serde(skip)]
    pub(super) preview: Result<u64, String>,
    pub level: &'static str,
    pub engine: String,
    pub version: String,
    pub title: String,
    pub checks: Vec<Check>,
    pub can_launch: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Check {
    pub level: &'static str,
    pub label: &'static str,
    pub detail: String,
}

pub(super) fn engine(root: &Path) -> Option<String> {
    let dir = root.join("renpy");
    let path = dir.join("vc_version.py");
    let regular = |p: &Path| {
        let m = p.symlink_metadata().ok()?;
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if m.file_attributes() & 0x400 != 0 {
                return None;
            }
        }
        (!m.is_symlink()).then_some(m)
    };
    if !(regular(&dir)?.is_dir() && regular(&path)?.is_file()) {
        return None;
    }
    let mut text = String::new();
    fs::File::open(&path)
        .ok()?
        .take(8192)
        .read_to_string(&mut text)
        .ok()?;
    text.lines().find_map(|line| {
        let (k, v) = line.split_once('=')?;
        if k.trim() != "version" {
            return None;
        }
        let v = v.trim().trim_start_matches('u').trim_matches(['\'', '"']);
        let fields: Vec<_> = v.split('.').collect();
        ((3..=4).contains(&fields.len())
            && fields
                .iter()
                .all(|s| !s.is_empty() && s.len() <= 10 && s.bytes().all(|c| c.is_ascii_digit())))
        .then(|| v.to_owned())
    })
}

pub(super) fn report(
    game: &Game,
    scan: &Scan,
    revision: Option<PatchRevision>,
    exe: bool,
    analysis: usize,
    stop: &dyn Fn() -> bool,
) -> Result<Report, String> {
    let d = &scan.details;
    let engine = engine(root(game)?).unwrap_or_default();
    let mut checks = Vec::new();
    let mut add = |level, label, detail| {
        checks.push(Check {
            level,
            label,
            detail,
        })
    };
    let (status, hint) = if engine == "8.6.2" || engine.starts_with("8.6.2.") {
        ("ok", format!("Ren’Py {engine} · 已有引擎回归样例"))
    } else if engine.is_empty() {
        (
            "warning",
            "未找到静态版本号，建议在游戏副本上试用。".to_owned(),
        )
    } else {
        (
            "warning",
            format!("Ren’Py {engine} · 尚未完整验证，建议先备份游戏。"),
        )
    };
    add(status, "游戏引擎", hint);
    let layout = match (d.loose, d.packed) {
        (true, true) => "混合发行包",
        (_, true) => "归档脚本",
        _ if scan.compiled > 0 => "散装编译脚本",
        _ => "源码脚本",
    };
    if scan.entries.is_empty() {
        add(
            "blocked",
            "脚本解析",
            scan.warnings
                .first()
                .cloned()
                .unwrap_or_else(|| "没有可翻译的内容。".into()),
        );
    } else {
        add(
            if scan.warnings.is_empty() {
                "ok"
            } else {
                "warning"
            },
            "脚本解析",
            format!(
                "{layout} · {} 个归档，{} 个编译脚本，{} 处文本",
                scan.archives,
                scan.compiled,
                scan.entries.len()
            ),
        );
    }
    if !scan.excluded.is_empty() {
        add(
            "warning",
            "默认语言表",
            format!(
                "保留游戏已有的 {} 条译文，自动排除同名原文。",
                scan.excluded.len()
            ),
        );
    }
    let preview = game.preview_patch(&scan.entries, stop);
    if stop() {
        return Err(SCAN_CANCELLED.into());
    }
    match &preview {
        Ok(bytes) => {
            add(
                "ok",
                "文本与补丁",
                "已逐条校验原文控制符，并在内存中生成、读回模拟补丁。".into(),
            );
            match game.check_patch_space(*bytes) {
                Ok(required) => add(
                    "ok",
                    "磁盘空间",
                    format!(
                        "游戏目录可用空间满足预估的 {} MiB。",
                        required.div_ceil(1 << 20)
                    ),
                ),
                Err(problem) => add("blocked", "磁盘空间", problem),
            }
        }
        Err(problem) if !scan.entries.is_empty() => add("blocked", "文本与补丁", problem.clone()),
        _ => (),
    }
    let estimates = estimate::defaults(scan, analysis, stop)?;
    for (mode, label) in [
        ("fast", "快速模式"),
        ("quality", "质量模式"),
        ("expert", "专家模式"),
    ] {
        let issue = &estimates[mode].problem;
        if !issue.is_empty() && preview.is_ok() {
            add("warning", label, format!("默认配置无法完成分批。{issue}"));
        }
    }
    let local = if revision.is_some() {
        "已有 DropLingo 补丁。"
    } else {
        ""
    };
    let info = match scan.native_chinese.status {
        "likely" => "检测到较完整的中文翻译，建议先在游戏设置中切换中文。",
        "partial" => "检测到部分中文翻译，可能仍有未翻译的剧情或界面。",
        "unknown" => "发现中文资源，完整性未知，请先检查游戏的语言菜单。",
        _ if d.localized => "未发现中文翻译。发现其他语言资源，安装后请切回原始语言。",
        _ => "未发现中文翻译。",
    };
    add(
        if d.chinese { "warning" } else { "ok" },
        "已有汉化",
        format!("{local}{info}"),
    );
    add(
        if scan.uncertain > 0 { "warning" } else { "ok" },
        "可见文字交叉检查",
        format!(
            "识别 {} 处额外显示位置，新增 {} 条待译原文。{} 处动态表达式需要运行时确认。",
            scan.supplemental_occurrences, scan.supplemental, scan.uncertain
        ),
    );
    let available = chinese_font().is_some() || droplingo_core::fonts::bundled_font().is_ok();
    let (status, detail) = if !available {
        ("warning", "未发现默认中文字体，请导入字体。")
    } else if d.custom_fonts {
        (
            "warning",
            "游戏自定义样式可能覆盖默认字体，发布后请查看实际显示检查。",
        )
    } else {
        ("ok", "已找到可用的中文字体。")
    };
    let font_detail = if available {
        format!(
            "{detail} 检出 {} 款需回退的字体，{} 处无法静态确认。使用中文字体时默认正体。",
            d.font_fallbacks.len(),
            d.unchecked_fonts
        )
    } else {
        detail.to_owned()
    };
    add(status, "中文字体", font_detail);
    match game.preflight(revision) {
        Err(e) => add("blocked", "补丁写入", e),
        Ok(()) => add("ok", "补丁写入", "目录可写，未发现同名文件冲突。".into()),
    }
    let level = checks
        .iter()
        .map(|c| c.level)
        .min_by_key(|s| match *s {
            "blocked" => 0,
            "warning" => 1,
            _ => 2,
        })
        .unwrap_or("warning");
    Ok(Report {
        native_chinese: scan.native_chinese.clone(),
        occurrences: scan.occurrences,
        supplemental: scan.supplemental,
        supplemental_occurrences: scan.supplemental_occurrences,
        uncertain: scan.uncertain,
        flow: scan.flow.clone(),
        translation_state: scan.flow.translation_state(
            if revision.is_some() {
                Some(game.read_patch()?)
            } else {
                None
            }
            .as_ref(),
        ),
        font_fallbacks: d.font_fallbacks.clone(),
        fallback_count: d.font_fallbacks.len(),
        unchecked_fonts: d.unchecked_fonts,
        unique: scan.original_unique,
        excluded: scan.excluded.clone(),
        estimates,
        preview,
        level,
        engine,
        version: d.version.clone(),
        title: d.title.clone(),
        checks,
        can_launch: exe,
    })
}

impl Jobs {
    fn launch_path(&self) -> Result<PathBuf, String> {
        let selected = self.exclusive()?;
        let s = selected.as_ref().ok_or(NO_GAME)?;
        if !s.compatibility.can_launch || !s.input.is_file() {
            return Err("请先将游戏启动 EXE 拖入 DropLingo，再点击启动。".into());
        }
        let game = s.game()?;
        if root(&game)? != s.input.parent().ok_or(NO_GAME)? || game.patch_revision()? != s.revision
        {
            return Err(CHANGED.to_owned());
        }
        Ok(s.input.clone())
    }
    pub fn launch_game(&self) -> Result<(), String> {
        let path = self.launch_path()?;
        std::process::Command::new(&path)
            .current_dir(path.parent().ok_or(NO_GAME)?)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("游戏启动失败，请检查启动程序及运行环境。{e}"))
    }
}
