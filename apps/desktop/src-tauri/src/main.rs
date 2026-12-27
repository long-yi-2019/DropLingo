#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(non_snake_case)]

use droplingo_desktop::{
    jobs::tasks::{
        patches::{fonts, ExportOptions, FontCheck, FontInfo, FontSettings, FontState, PatchState},
        Preview,
    },
    jobs::{
        tasks::{
            check_terms, Analysis, Calibration, Forecast, Intent, Options, Rule, RuleSet, Task,
            TaskProgress, Term, Usage,
        },
        GameInfo, Jobs, ScanProgress, Translation,
    },
    library::{Library, LibraryCover, LibraryEntry, LibraryStore},
    package,
    settings::{Settings, SettingsInput, SettingsStore},
    store::{memory::MemorySource, NotePage, Page},
};
use std::{path::PathBuf, process::Command, sync::Arc};
use tauri::{ipc::Channel, State};
use tauri_plugin_dialog::DialogExt;

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Summary {
    #[serde(flatten)]
    game: GameInfo,
    usage: Option<Usage>,
    tasks: Vec<Task>,
    tasks_unavailable: bool,
}

struct Desktop {
    library: LibraryStore,
    jobs: Jobs,
    settings: SettingsStore,
}

type AppState<'a> = State<'a, Arc<Desktop>>;

// Blocking HTTP and game I/O must never run on the webview or Tokio threads.
async fn background<T: Send + 'static>(
    state: AppState<'_>,
    task: impl FnOnce(&Desktop) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let app = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || task(&app))
        .await
        .map_err(|_| "后台任务意外中断，请重新打开应用。".to_string())?
}

#[tauri::command]
async fn library_list(state: AppState<'_>) -> Result<Library, String> {
    background(state, |app| app.library.list()).await
}

#[tauri::command]
async fn library_cover(state: AppState<'_>, path: String) -> Result<Option<LibraryCover>, String> {
    background(state, move |app| app.library.cover(&path)).await
}

#[tauri::command]
fn set_preview(state: AppState<'_>, enabled: bool) -> Result<(), String> {
    state.jobs.set_preview(enabled)
}

#[tauri::command]
async fn library_remember(
    state: AppState<'_>,
    entry: LibraryEntry,
    previous_path: Option<String>,
) -> Result<Library, String> {
    background(state, move |app| {
        app.library.remember(&entry, previous_path.as_deref())
    })
    .await
}

#[tauri::command]
async fn library_pin(state: AppState<'_>, path: String, pinned: bool) -> Result<Library, String> {
    background(state, move |app| app.library.pin(&path, pinned)).await
}

#[tauri::command]
async fn library_remove(state: AppState<'_>, path: String) -> Result<Library, String> {
    background(state, move |app| app.library.remove(&path)).await
}

#[tauri::command]
async fn get_settings(state: AppState<'_>) -> Result<Settings, String> {
    background(state, |app| app.settings.get()).await
}

#[tauri::command]
async fn save_settings(state: AppState<'_>, input: SettingsInput) -> Result<Settings, String> {
    background(state, move |app| app.settings.save(input)).await
}

#[tauri::command]
async fn test_connection(state: AppState<'_>, input: SettingsInput) -> Result<(), String> {
    background(state, move |app| app.settings.test_connection(input)).await
}

#[tauri::command]
async fn scan(
    state: AppState<'_>,
    path: PathBuf,
    progress: Channel<ScanProgress>,
) -> Result<Summary, String> {
    background(state, move |app| {
        let mut game = app.jobs.scan_with_progress(&path, |update| {
            if progress.send(update).is_err() {
                let _ = app.jobs.cancel();
            }
        })?;
        let tasks = app.settings.workspace().and_then(|w| app.jobs.tasks(&w));
        let tasks_unavailable = tasks.is_err();
        let tasks = tasks.unwrap_or_else(|e| {
            game.warnings.push(format!("无法读取本地任务。{e}"));
            Vec::new()
        });
        Ok(Summary {
            game,
            usage: app
                .settings
                .workspace()
                .and_then(|w| app.jobs.get_usage(&w))
                .ok(),
            tasks,
            tasks_unavailable,
        })
    })
    .await
}

#[tauri::command]
async fn forecast(
    state: AppState<'_>,
    options: Options,
    resume: bool,
    include_analysis: bool,
) -> Result<Forecast, String> {
    background(state, move |app| {
        app.jobs.forecast(
            &app.settings.workspace()?,
            options,
            resume,
            include_analysis,
        )
    })
    .await
}

#[tauri::command]
async fn run_task(
    state: AppState<'_>,
    options: Options,
    resume: bool,
    calibration: Option<Calibration>,
    preview: Option<bool>,
    progress: Channel<TaskProgress>,
) -> Result<Task, String> {
    background(state, move |app| {
        let (w, provider) = app.settings.task_provider()?;
        let report = |update| {
            // Stop sending text if the receiver has disappeared.
            if progress.send(update).is_err() {
                let _ = app.jobs.cancel();
            }
        };
        match calibration {
            Some(cap) => app.jobs.calibrate_with_preview(
                &w,
                &provider,
                options,
                cap,
                preview.unwrap_or(false),
                report,
            ),
            None => app.jobs.run_with_preview(
                &w,
                &provider,
                options,
                resume,
                preview.unwrap_or(false),
                report,
            ),
        }
    })
    .await
}

#[tauri::command]
async fn analyze(state: AppState<'_>, force: Option<bool>) -> Result<Analysis, String> {
    background(state, move |app| {
        let (w, provider) = app.settings.task_provider()?;
        app.jobs
            .analyze_with_cache(Some(&w), &provider, force.unwrap_or(false))
    })
    .await
}

#[tauri::command]
async fn memories(state: AppState<'_>, offset: usize, limit: usize) -> Result<NotePage, String> {
    background(state, move |app| {
        app.jobs.memories(&app.settings.workspace()?, offset, limit)
    })
    .await
}
#[tauri::command]
async fn get_usage(state: AppState<'_>) -> Result<Usage, String> {
    background(state, |app| app.jobs.get_usage(&app.settings.workspace()?)).await
}
#[tauri::command]
async fn reset_usage(state: AppState<'_>, expected: Usage) -> Result<(), String> {
    background(state, move |app| {
        app.jobs.reset_usage(&app.settings.workspace()?, &expected)
    })
    .await
}

#[tauri::command]
async fn tasks(state: AppState<'_>) -> Result<Vec<Task>, String> {
    background(state, |app| app.jobs.tasks(&app.settings.workspace()?)).await
}

#[tauri::command]
async fn memory_sources(state: AppState<'_>, mode: String) -> Result<Vec<MemorySource>, String> {
    background(state, move |app| {
        app.jobs.memory_sources(&app.settings.workspace()?, &mode)
    })
    .await
}

#[tauri::command]
async fn memory_preview(state: AppState<'_>, mode: String, id: String) -> Result<Preview, String> {
    background(state, move |app| {
        app.jobs
            .memory_preview(&app.settings.workspace()?, &mode, &id)
    })
    .await
}

#[tauri::command]
async fn forget_memory(state: AppState<'_>, mode: String, id: String) -> Result<(), String> {
    background(state, move |app| {
        app.jobs
            .forget_memory(&app.settings.workspace()?, &mode, &id)
    })
    .await
}

#[tauri::command]
async fn clear_analysis(state: AppState<'_>) -> Result<bool, String> {
    background(state, |app| {
        app.jobs.clear_analysis(&app.settings.workspace()?)
    })
    .await
}

#[tauri::command]
async fn clear_task(state: AppState<'_>, mode: String) -> Result<(), String> {
    background(state, move |app| {
        app.jobs.clear_task(&app.settings.workspace()?, &mode)
    })
    .await
}

#[tauri::command]
async fn prepare_expert(
    state: AppState<'_>,
    options: Options,
    resume: bool,
    replace: Option<bool>,
) -> Result<Task, String> {
    background(state, move |app| {
        let intent = if resume {
            Intent::Resume
        } else if replace.unwrap_or_default() {
            Intent::Replace
        } else {
            Intent::Create
        };
        app.jobs
            .prepare_expert(&app.settings.workspace()?, options, intent)
    })
    .await
}

#[tauri::command]
async fn save_options(state: AppState<'_>, options: Options) -> Result<Task, String> {
    background(state, move |app| {
        app.jobs.save_options(&app.settings.workspace()?, options)
    })
    .await
}

#[tauri::command]
async fn refused_rows(state: AppState<'_>, mode: String, offset: usize) -> Result<Page, String> {
    background(state, move |app| {
        app.jobs
            .refused_rows(&app.settings.workspace()?, &mode, offset)
    })
    .await
}

#[tauri::command]
async fn save_refused(
    state: AppState<'_>,
    mode: String,
    id: usize,
    target: String,
) -> Result<Task, String> {
    background(state, move |app| {
        app.jobs
            .save_refused(&app.settings.workspace()?, &mode, id, target)
    })
    .await
}

#[tauri::command]
async fn inspect_integrity(
    state: AppState<'_>,
    mode: Option<String>,
) -> Result<droplingo_desktop::jobs::tasks::integrity::Integrity, String> {
    background(state, move |app| {
        let workspace = app.settings.workspace().ok();
        app.jobs
            .inspect_integrity(workspace.as_ref(), mode.as_deref())
    })
    .await
}

#[tauri::command]
async fn display_page(
    state: AppState<'_>,
    ticket: String,
    page: usize,
) -> Result<droplingo_desktop::jobs::tasks::display::DisplayCoverage, String> {
    background(state, move |app| app.jobs.display_page(&ticket, page)).await
}

#[tauri::command]
async fn repair_displays(
    state: AppState<'_>,
    mode: Option<String>,
    ticket: String,
    edits: std::collections::BTreeMap<String, String>,
    page: Option<usize>,
) -> Result<droplingo_desktop::jobs::tasks::integrity::Integrity, String> {
    background(state, move |app| {
        app.jobs.repair_display_page(
            &app.settings.workspace()?,
            mode.as_deref(),
            &ticket,
            edits,
            page.unwrap_or(0),
        )
    })
    .await
}

#[tauri::command]
async fn repair_lookups(
    state: AppState<'_>,
    mode: Option<String>,
) -> Result<droplingo_desktop::jobs::tasks::integrity::Integrity, String> {
    background(state, move |app| {
        app.jobs
            .repair_lookups(&app.settings.workspace()?, mode.as_deref())
    })
    .await
}

#[tauri::command]
async fn repair_visible(state: AppState<'_>, ticket: String) -> Result<usize, String> {
    background(state, move |app| {
        let (w, provider) = app.settings.task_provider()?;
        app.jobs.repair_visible(&w, &provider, &ticket)
    })
    .await
}

#[tauri::command]
async fn retry_repair(state: AppState<'_>, mode: String, id: usize) -> Result<Task, String> {
    background(state, move |app| {
        let (w, provider) = app.settings.task_provider()?;
        app.jobs.retry_repair(&w, &provider, &mode, id)
    })
    .await
}

#[tauri::command]
async fn publish_repairs(state: AppState<'_>, mode: String) -> Result<Translation, String> {
    background(state, move |app| {
        app.jobs.publish_repairs(&app.settings.workspace()?, &mode)
    })
    .await
}

#[tauri::command]
async fn rows(
    state: AppState<'_>,
    query: String,
    filter: String,
    scene: String,
    offset: usize,
    limit: usize,
) -> Result<Page, String> {
    background(state, move |app| {
        app.jobs.rows(
            &app.settings.workspace()?,
            &query,
            &filter,
            &scene,
            offset,
            limit,
        )
    })
    .await
}

#[tauri::command]
async fn scenes(state: AppState<'_>) -> Result<Vec<String>, String> {
    background(state, |app| app.jobs.scenes(&app.settings.workspace()?)).await
}

#[tauri::command]
async fn context(state: AppState<'_>, id: usize) -> Result<Vec<String>, String> {
    background(state, move |app| {
        app.jobs.context(&app.settings.workspace()?, id)
    })
    .await
}

#[tauri::command]
async fn edit_row(
    state: AppState<'_>,
    id: usize,
    target: String,
    locked: bool,
) -> Result<Task, String> {
    background(state, move |app| {
        app.jobs
            .edit_row(&app.settings.workspace()?, id, target, locked)
    })
    .await
}

#[tauri::command]
async fn retranslate(
    state: AppState<'_>,
    ids: Vec<usize>,
    options: Options,
) -> Result<Task, String> {
    background(state, move |app| {
        let (w, provider) = app.settings.task_provider()?;
        app.jobs.retranslate(&w, &provider, &ids, options)
    })
    .await
}

#[tauri::command]
async fn publish(state: AppState<'_>) -> Result<Translation, String> {
    background(state, |app| app.jobs.publish(&app.settings.workspace()?)).await
}

#[tauri::command]
async fn export_terms(
    state: AppState<'_>,
    app: tauri::AppHandle,
    terms: Vec<Term>,
) -> Result<bool, String> {
    background(state, move |_| {
        check_terms(&terms)?;
        save_json(&app, "DropLingo-terms.json", &terms)
    })
    .await
}

#[tauri::command]
async fn export_rules(
    state: AppState<'_>,
    app: tauri::AppHandle,
    rules: Vec<Rule>,
) -> Result<bool, String> {
    background(state, move |_| {
        RuleSet::new(&rules, &[])?;
        save_json(&app, "DropLingo-rules.json", &rules)
    })
    .await
}

fn save_json(
    app: &tauri::AppHandle,
    name: &str,
    data: &impl serde::Serialize,
) -> Result<bool, String> {
    let Some(file) = app
        .dialog()
        .file()
        .set_file_name(name)
        .add_filter("JSON", &["json"])
        .blocking_save_file()
    else {
        return Ok(false);
    };
    let path = file.into_path().map_err(|_| "请选择本地文件。")?;
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("json"))
    {
        return Err("请选择 .json 文件。".into());
    }
    let mut out =
        std::fs::File::create_new(path).map_err(|_| "无法创建文件，请选用可写目录和新文件名。")?;
    serde_json::to_writer_pretty(&mut out, data).map_err(|_| "JSON 导出失败。")?;
    out.sync_all().map_err(|_| "文件保存失败。")?;
    Ok(true)
}

#[tauri::command]
fn pause(state: AppState<'_>) -> Result<(), String> {
    state.jobs.pause()
}

#[tauri::command]
fn cancel(state: AppState<'_>) -> Result<(), String> {
    state.jobs.cancel()
}

#[tauri::command]
async fn uninstall(state: AppState<'_>) -> Result<(), String> {
    background(state, |app| match app.settings.workspace() {
        Ok(w) => app.jobs.uninstall_managed(&w),
        Err(_) => app.jobs.uninstall(),
    })
    .await
}

#[tauri::command]
async fn open_folder(state: AppState<'_>) -> Result<(), String> {
    background(state, |app| {
        let folder = app.jobs.folder()?;
        let windows = std::env::var_os("SystemRoot").ok_or("未找到 Windows 目录。")?;
        Command::new(PathBuf::from(windows).join("explorer.exe"))
            .arg(folder)
            .spawn()
            .map(|_| ())
            .map_err(|_| "无法打开游戏目录，请检查文件夹是否仍在。".into())
    })
    .await
}

#[tauri::command]
async fn launch_game(state: AppState<'_>) -> Result<(), String> {
    background(state, move |app| app.jobs.launch_game()).await
}

#[tauri::command]
async fn font_state(state: AppState<'_>) -> Result<FontState, String> {
    background(state, move |app| {
        app.jobs.font_state(&app.settings.workspace()?)
    })
    .await
}

#[tauri::command]
async fn inspect_font(state: AppState<'_>, path: String) -> Result<FontInfo, String> {
    background(state, move |_| fonts::inspect_font(&path)).await
}

#[tauri::command]
async fn preview_font(state: AppState<'_>, font: String) -> Result<tauri::ipc::Response, String> {
    background(state, move |app| {
        app.jobs.preview_font(&font).map(tauri::ipc::Response::new)
    })
    .await
}

#[tauri::command]
async fn check_fonts(
    state: AppState<'_>,
    settings: FontSettings,
) -> Result<Vec<FontCheck>, String> {
    background(state, move |app| app.jobs.check_fonts(&settings)).await
}

#[tauri::command]
async fn apply_fonts(state: AppState<'_>, settings: FontSettings) -> Result<(), String> {
    background(state, move |app| {
        app.jobs.apply_fonts(&app.settings.workspace()?, settings)
    })
    .await
}

#[tauri::command]
async fn inspect_package(state: AppState<'_>, path: PathBuf) -> Result<package::Metadata, String> {
    background(state, move |_| package::inspect(&path)).await
}

#[tauri::command]
async fn preview_package(state: AppState<'_>, path: PathBuf) -> Result<package::Preview, String> {
    background(state, move |app| app.jobs.preview_package(&path)).await
}

#[tauri::command]
async fn install_package(
    state: AppState<'_>,
    path: PathBuf,
    digest: String,
    partial: bool,
) -> Result<(), String> {
    background(state, move |app| {
        app.jobs
            .install_package(&app.settings.workspace()?, &path, &digest, partial)
    })
    .await
}

#[tauri::command]
async fn patch_state(state: AppState<'_>) -> Result<PatchState, String> {
    background(state, move |app| {
        app.jobs.patch_state(&app.settings.workspace()?)
    })
    .await
}

#[tauri::command]
async fn restore_patch(state: AppState<'_>, id: String) -> Result<(), String> {
    background(state, move |app| {
        app.jobs.restore_patch(&app.settings.workspace()?, &id)
    })
    .await
}

#[tauri::command]
async fn delete_backup(state: AppState<'_>, id: String) -> Result<(), String> {
    background(state, move |app| {
        app.jobs.delete_backup(&app.settings.workspace()?, &id)
    })
    .await
}

#[tauri::command]
async fn complete_patch(state: AppState<'_>) -> Result<Task, String> {
    background(state, move |app| {
        app.jobs.complete_patch(&app.settings.workspace()?)
    })
    .await
}

#[tauri::command]
async fn export_package(
    state: AppState<'_>,
    app: tauri::AppHandle,
    options: ExportOptions,
) -> Result<bool, String> {
    background(state, move |desktop| {
        let (label, ext) = match options.format.as_str() {
            "dlpatch" => ("DropLingo 标准补丁", "dlpatch"),
            "zip" => ("独立汉化补丁", "zip"),
            _ => return Err("未知格式。".into()),
        };
        let Some(out) = app
            .dialog()
            .file()
            .set_file_name(format!("DropLingo-zh-CN.{ext}"))
            .add_filter(label, &[ext])
            .blocking_save_file()
        else {
            return Ok(false);
        };
        let path = out.into_path().map_err(|_| "请选择本地文件。")?;
        desktop
            .jobs
            .export_package(&desktop.settings.workspace()?, &path, options)?;
        Ok(true)
    })
    .await
}

// A broken WebView cannot display our React error messages.
fn startup_error(title: &str, help: &str) -> ! {
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title(title)
        .set_description(help)
        .show();
    std::process::exit(1)
}

fn main() {
    if !matches!(tauri::webview_version(), Ok(version) if !version.trim().is_empty()) {
        startup_error(
            "DropLingo 无法启动 · WebView2 不可用",
            "请完整解压压缩包，保留 WebView2Loader.dll。若仍无法打开，请从微软官网安装或修复 Microsoft Edge WebView2 运行时，再启动 DropLingo。",
        );
    }
    let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|p| !p.is_empty()) else {
        startup_error(
            "DropLingo 无法启动",
            "无法定位当前用户的应用数据目录。请检查 Windows 用户配置和 LOCALAPPDATA。",
        );
    };
    let profile = PathBuf::from(local).join("DropLingo");
    let state = Arc::new(Desktop {
        library: LibraryStore::new(profile.clone()),
        jobs: Jobs::default(),
        settings: SettingsStore::new(profile),
    });
    tauri::Builder::default()
        .manage(state)
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            library_list,
            library_cover,
            set_preview,
            library_remember,
            library_pin,
            library_remove,
            get_settings,
            save_settings,
            memories,
            get_usage,
            reset_usage,
            test_connection,
            scan,
            forecast,
            run_task,
            memory_sources,
            memory_preview,
            forget_memory,
            tasks,
            analyze,
            clear_analysis,
            clear_task,
            pause,
            prepare_expert,
            save_options,
            rows,
            scenes,
            context,
            edit_row,
            refused_rows,
            save_refused,
            inspect_integrity,
            repair_lookups,
            repair_displays,
            display_page,
            repair_visible,
            retry_repair,
            publish_repairs,
            retranslate,
            publish,
            export_terms,
            export_rules,
            cancel,
            uninstall,
            open_folder,
            export_package,
            launch_game,
            font_state,
            inspect_font,
            preview_font,
            check_fonts,
            apply_fonts,
            inspect_package,
            preview_package,
            install_package,
            patch_state,
            restore_patch,
            delete_backup,
            complete_patch
        ])
        .run(tauri::generate_context!())
        .unwrap_or_else(|_| {
            startup_error(
                "DropLingo 启动失败",
                "请检查压缩包是否完整解压、用户目录是否可写，以及 Microsoft Edge WebView2 运行时是否正常。",
            )
        });
}
