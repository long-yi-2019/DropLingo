use droplingo_core::{chinese_font, translate, Game, MockTranslator, Scan, Translator};
use droplingo_model::OpenAiTranslator;
use serde_json::{json, Value};
use std::{env, fs, path::Path, process::ExitCode, time::Duration};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const HELP: &str = "Ren'Py 游戏汉化工具

  droplingo scan <EXE 或游戏目录>
  droplingo translate <EXE 或游戏目录> [--target zh-CN] [--dictionary 文件]
  droplingo uninstall <EXE 或游戏目录>

默认翻译为简体中文。在线翻译使用环境变量 DROPLINGO_BASE_URL（含 /v1）、
DROPLINGO_MODEL 和 DROPLINGO_API_KEY。译文服务将收到游戏文本及角色信息。
--dictionary 使用原文到中文的 JSON 词典，全程离线。
支持 .rpy 源码。Windows 还可解析散装或标准 .rpa 归档（RPA-3.0）中的 .rpyc（RPC2）。
仅支持未加保护的标准格式。扫描不启动游戏，不修改原始脚本或归档。
scan 将 JSON 写入标准输出，进度写入标准错误。";

fn main() -> ExitCode {
    let args: Vec<_> = env::args().skip(1).collect();
    if args.is_empty() || matches!(args[0].as_str(), "-h" | "--help" | "--version" | "-V") {
        println!("DropLingo {VERSION}");
        if args.is_empty() || matches!(args[0].as_str(), "-h" | "--help") {
            println!("{HELP}");
        }
        return ExitCode::SUCCESS;
    }
    match run(&args) {
        Ok(value) => {
            println!("{value:#}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("DropLingo  {e}");
            ExitCode::FAILURE
        }
    }
}

fn scan_game(game: &Game) -> Result<Scan, String> {
    game.scan_with_progress(
        |progress| match (progress.stage, progress.done, progress.total) {
            ("archives", 0, 0) => eprintln!("正在检查游戏目录并读取归档…"),
            ("scripts", 0, total) => eprintln!("正在解析脚本，共 {total} 个文件…"),
            ("extract", 0, _) => eprintln!("正在提取文本…"),
            _ => {}
        },
        &|| false,
    )
}

fn run(args: &[String]) -> Result<Value, String> {
    let [command, path, options @ ..] = args else {
        return Err("请提供游戏路径。运行 droplingo --help 查看用法。".into());
    };
    let game = Game::open(Path::new(path))?;
    match command.as_str() {
        "scan" if options.is_empty() => {
            let scan = scan_game(&game)?;
            let installed = game.installed()?;
            let installed_patch = if installed {
                Some(game.read_patch()?)
            } else {
                None
            };
            let entries: Vec<_> = scan
                .entries
                .iter()
                .map(|e| {
                    json!({
                        "source":e.source,"kind":format!("{:?}",e.kind).to_ascii_lowercase(),
                        "speaker":e.speaker,"file":e.file,"line":e.line
                    })
                })
                .collect();
            Ok(json!({
                "game": game.directory(),
                "entries": entries,
                "count": entries.len(),
                "occurrences": scan.occurrences,
                "originalUnique":scan.original_unique,
                "nativeChinese":scan.native_chinese,
                "supplemental":scan.supplemental,
                "supplementalOccurrences":scan.supplemental_occurrences,
                "uncertain":scan.uncertain,
                "flow":scan.flow,
                "translationState":scan.flow.translation_state(installed_patch.as_ref()),
                "fontFallbacks":scan.details.font_fallbacks,
                "uncheckedFonts":scan.details.unchecked_fonts,
                "excluded":scan.excluded,
                "archives": scan.archives,
                "compiled": scan.compiled,
                "installed": installed,
                "warnings": scan.warnings
            }))
        }
        "uninstall" if options.is_empty() => {
            game.uninstall()?;
            Ok(json!({"removed":true}))
        }
        "translate" => {
            let revision = game.patch_revision()?;
            let scan = scan_game(&game)?;
            for warning in &scan.warnings {
                eprintln!("注意  {warning}");
            }
            let mut translator = provider(options)?;
            game.preflight(revision)?;
            game.check_patch_space(game.preview_patch(&scan.entries, &|| false)?)?;
            eprintln!(
                "正在翻译 {} 处文字，目标语言为简体中文…",
                scan.entries.len()
            );
            let map = translate(&scan.entries, translator.as_mut(), 24)?;
            let font = chinese_font();
            // A game update can change dialogue or introduce a conflicting
            // archive during the model call. Recheck silently before publishing.
            let current = Game::open(Path::new(path))?;
            const CHANGED: &str = "翻译期间游戏文件发生变化，未安装本次译文。请重新扫描。";
            if current.directory() != game.directory() {
                return Err(CHANGED.into());
            }
            let checked = current.scan()?;
            if checked.entries != scan.entries
                || checked.excluded != scan.excluded
                || checked.scenes != scan.scenes
                || checked.details.font_fallbacks != scan.details.font_fallbacks
            {
                return Err(CHANGED.into());
            }
            let mut warnings = checked.warnings;
            if font.is_none() {
                warnings.push("未检测到 Windows 中文字体，将使用游戏原字体。".into());
            }
            let (patch, _) = current.install_with_fonts(
                &map,
                font.as_deref(),
                &checked.details.font_fallbacks,
                revision,
            )?;
            Ok(json!({"count":map.len(),"patch":patch,"warnings":warnings,"font":font}))
        }
        _ => Err("命令或选项无效。请运行 droplingo --help。".into()),
    }
}

fn provider(options: &[String]) -> Result<Box<dyn Translator>, String> {
    let mut dictionary = None;
    let mut target = None;
    for pair in options.chunks(2) {
        let [flag, value] = pair else {
            return Err("缺少选项值。请运行 droplingo --help。".into());
        };
        match flag.as_str() {
            "--dictionary" if dictionary.is_none() => dictionary = Some(value),
            "--target" if target.is_none() => target = Some(value.as_str()),
            _ => return Err("不支持或重复的选项。请运行 droplingo --help。".into()),
        }
    }
    if target.unwrap_or("zh-CN") != "zh-CN" {
        return Err("当前只支持 --target zh-CN。".into());
    }
    if let Some(path) = dictionary {
        let data = fs::read_to_string(path).map_err(|e| format!("无法读取词典 {path}  {e}"))?;
        let dict = serde_json::from_str(data.trim_start_matches('\u{feff}'))
            .map_err(|e| format!("词典须为 UTF-8 JSON 原文到译文映射。{e}"))?;
        return Ok(Box::new(MockTranslator(dict)));
    }

    let var = |key: &str| {
        env::var(key).map_err(|_| format!("请设置 {key}，或提供 --dictionary 进行离线测试。"))
    };
    Ok(Box::new(OpenAiTranslator::new(
        &var("DROPLINGO_BASE_URL")?,
        &var("DROPLINGO_MODEL")?,
        &env::var("DROPLINGO_API_KEY").unwrap_or_default(),
        Duration::from_secs(90),
    )?))
}
