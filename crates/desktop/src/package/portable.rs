// GPL-3.0-only. Additional permission for patch output: see PATCH-EXCEPTION.txt at the repository root.
//! Generate a standalone Ren'Py script locally. Never copy an installed .rpy.
use super::{archive, digest, Metadata};
use droplingo_core::{
    fonts::{bundled_font, bundled_license, FontSettings, PORTABLE_FONT, PORTABLE_LICENSE},
    portable_with_lookups,
};
use std::{collections::BTreeMap, fs, path::Path};

const FONT_SHA256: &str = "faa6c9df652116dde789d351359f3d7e5d2285a2b2a1f04a2d7244df706d5ea9";
const LICENSE_SHA256: &str = "6a73f9541c2de74158c0e7cf6b0a58ef774f5a780bf191f2d7ec9cc53efe2bf2";
const ASSETS_ERROR: &str = "随包字体或许可文件已更改，请重新解压完整的 DropLingo。";

fn label<'a>(field: &'a str, fallback: &'a str) -> &'a str {
    if field.trim().is_empty() {
        fallback
    } else {
        field.trim()
    }
}

fn instructions(meta: &Metadata, count: usize, settings: &FontSettings) -> String {
    let font = if settings.styles().iter().all(|s| s.font == "original") {
        "沿用游戏原字体。包内附有开源字体及许可，此配置不会加载该字体。"
    } else {
        "使用随包开源字体。请保留字体文件及其许可。"
    };
    format!("DropLingo 简体中文补丁\n\
        游戏　{}\n游戏版本　{}\n补丁版本　{}\n作者　{}\n译文　{count} 条\n字体　{font}\n\n\
        安装\n\
        1. 确认来源可信并核对游戏版本。退出游戏，先备份整个游戏目录。\n\
        2. 将 ZIP 解压至空目录。如果有重名文件或已有其他汉化补丁，先卸载旧补丁或使用干净的游戏副本。请勿覆盖原文件。\n\
        3. 把解压出的 game 目录下的文件按原目录结构复制到游戏的 game 目录。\n\
        4. 通过原游戏启动程序打开游戏，使用原始语言即可。无需安装 DropLingo。\n\n\
        卸载\n\
        退出游戏，删除本次安装的以下三个文件，以及游戏可能生成的 game/zz_droplingo.rpyc。\n\
        game/zz_droplingo.rpy\n\
        game/{PORTABLE_FONT}\n\
        game/{PORTABLE_LICENSE}\n\
        请保留其他文件。如有疑问，请恢复安装前的完整备份。\n",
        meta.game_name, label(&meta.game_version, "未注明"), meta.patch_version,
        label(&meta.author, "匿名")
    ).replace('\n', "\r\n")
}

pub fn write_zip(
    path: &Path,
    metadata: &Metadata,
    translations: &BTreeMap<String, String>,
    settings: &FontSettings,
) -> Result<(), String> {
    write_zip_with_lookups(path, metadata, translations, settings, &Default::default())
}
pub fn write_zip_with_lookups(
    path: &Path,
    metadata: &Metadata,
    translations: &BTreeMap<String, String>,
    settings: &FontSettings,
    plan: &droplingo_core::LookupPlan,
) -> Result<(), String> {
    metadata.check()?;
    let script = portable_with_lookups(translations, settings, plan)?;
    // Only redistribute the exact face and license shipped with this build.
    let font = fs::read(bundled_font()?).map_err(|_| ASSETS_ERROR)?;
    let license = fs::read_to_string(bundled_license()?).map_err(|_| ASSETS_ERROR)?;
    if digest(&font) != FONT_SHA256
        || digest(license.replace("\r\n", "\n").as_bytes()) != LICENSE_SHA256
    {
        return Err(ASSETS_ERROR.into());
    }
    let readme = instructions(metadata, translations.len(), settings);
    archive::export(
        path,
        "zip",
        &[
            ("game/zz_droplingo.rpy", script.as_bytes()),
            (&format!("game/{PORTABLE_FONT}"), &font),
            (&format!("game/{PORTABLE_LICENSE}"), license.as_bytes()),
            ("README.txt", readme.as_bytes()),
        ],
    )
}
