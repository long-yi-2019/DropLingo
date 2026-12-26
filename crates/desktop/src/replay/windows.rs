//! The host copies inert data only. Pin the minimal SDK by content, including
//! compiled modules, before *any* child process is started.
use super::{process, runtime, summarize, Game, Report};
use sha2::{Digest, Sha256};
use std::{
    env,
    fs::{self, File},
    io::{self, Read, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    thread,
};
const PIN: &str = include_str!("../../../../scripts/replay/sdk.sha256");
const LAUNCH: &str = include_str!("../../../../scripts/replay/launch.py");
const PROBE: &str = include_str!("../../../../scripts/replay/probe.rpy");
const WIN: &str = "lib/py3-windows-x86_64";
const ERROR: &str = "隔离回放不可用，请检查 Windows AppContainer 权限、SDK 和临时目录可用空间。";
const CANCELLED: &str = "隔离回放已取消。";
const LIMIT: u64 = 32 << 30;

pub(super) fn sdk() -> Option<PathBuf> {
    let candidate = env::var_os("DROPLINGO_RENPY_SDK")
        .map(PathBuf::from)
        .or_else(|| Some(env::current_exe().ok()?.parent()?.join("replay/sdk")))?;
    (candidate.is_absolute()
        && candidate.join("renpy.py").is_file()
        && candidate.join(WIN).join("python.exe").is_file())
    .then_some(candidate)
}

fn check_file(path: &Path) -> io::Result<fs::Metadata> {
    let m = path.symlink_metadata()?;
    if m.file_attributes() & 0x400 != 0 || (!m.is_file() && !m.is_dir()) {
        return Err(io::Error::other("回放目录含链接或特殊文件。"));
    }
    Ok(m)
}

fn allowed(name: &str) -> bool {
    let Some((_, ext)) = name.rsplit_once('.') else {
        return false;
    };
    matches!(
        ext,
        "rpy"
            | "rpym"
            | "rpyc"
            | "rpymc"
            | "rpa"
            | "ttf"
            | "otf"
            | "ttc"
            | "woff2"
            | "woff"
            | "png"
            | "webp"
            | "jpg"
            | "jpeg"
            | "gif"
            | "avif"
            | "bmp"
            | "svg"
            | "webm"
            | "mp4"
            | "ogv"
            | "opus"
            | "mp3"
            | "ogg"
            | "wav"
            | "flac"
            | "m4a"
            | "json"
            | "txt"
    )
}

fn collect(
    root: &Path,
    rel: &str,
    sdk: bool,
    entries: &mut Vec<String>,
    cancelled: &dyn Fn() -> bool,
) -> io::Result<()> {
    if cancelled() {
        return Err(io::Error::other(CANCELLED));
    }
    if rel.matches('/').count() > 24 || entries.len() >= 200000 {
        return Err(io::Error::other("文件数或路径深度超过回放上限。"));
    }
    let src = root.join(rel);
    if check_file(&src)?.is_file() {
        entries.push(rel.to_owned());
        return Ok(());
    }
    for item in src.read_dir()? {
        let item = item?;
        let name = item
            .file_name()
            .into_string()
            .map_err(|_| io::Error::other("路径编码异常"))?;
        if name.starts_with('.')
            || name.ends_with([' ', '.'])
            || name.contains(['/', '\\', ':'])
            || name == "__pycache__"
        {
            continue;
        }
        let part = if rel.is_empty() {
            name.clone()
        } else {
            format!("{rel}/{name}")
        };
        if !sdk {
            let lower = name.to_ascii_lowercase();
            if matches!(
                lower.as_str(),
                "saves" | "cache" | "backup" | "backups" | "persistent" | "zz_droplingo.rpyc"
            ) {
                continue;
            }
            if !item.file_type()?.is_dir() && !allowed(&lower) {
                continue;
            }
        } else if rel == WIN
            && (name.eq_ignore_ascii_case("d3dcompiler_47.dll")
                || !(name.ends_with(".dll") || name.ends_with(".txt") || name == "python.exe"))
        {
            continue;
        }
        collect(root, &part, sdk, entries, cancelled)?;
    }
    Ok(())
}

fn stage(src: &Path, dest: &Path, sdk: bool, cancelled: &dyn Fn() -> bool) -> io::Result<()> {
    check_file(src)?;
    let mut entries = Vec::new();
    if sdk {
        for path in ["LICENSE.txt", "renpy.py", "renpy", "lib/python3.12", WIN] {
            collect(src, path, true, &mut entries, cancelled)?;
        }
        entries.sort_unstable();
    } else {
        collect(src, "", false, &mut entries, cancelled)?;
    }
    let mut total = 0u64;
    let mut manifest = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    for path in entries {
        let p = src.join(&path);
        let dst = dest.join(&path);
        let mut input = File::options()
            .read(true)
            .custom_flags(0x0020_0000)
            .open(&p)?;
        let meta = input.metadata()?;
        if !meta.is_file() || meta.file_attributes() & 0x400 != 0 || meta.len() > LIMIT - total {
            return Err(io::Error::other("回放副本超过 32 GiB 或遇到异常路径。"));
        }
        total += meta.len();
        fs::create_dir_all(dst.parent().unwrap())?;
        let mut file = File::create_new(&dst)?;
        let mut digest = Sha256::new();
        let mut left = meta.len();
        while left > 0 {
            if cancelled() {
                return Err(io::Error::other(CANCELLED));
            }
            let size = buf.len().min(left as usize);
            input.read_exact(&mut buf[..size])?;
            file.write_all(&buf[..size])?;
            if sdk {
                digest.update(&buf[..size]);
            }
            left -= size as u64;
        }
        if sdk {
            manifest.update(path.as_bytes());
            manifest.update([0u8]);
            manifest.update(digest.finalize());
        }
    }
    if sdk && format!("{:x}", manifest.finalize()) != PIN.trim() {
        return Err(io::Error::other("SDK 版本或文件校验失败，已取消回放。"));
    }
    Ok(())
}

// The child cannot read DropLingo's install directory. Only redirect our own
// known font inside the staged header. Do not follow paths from game content,
// re-generate old patches with new logic, or touch user dialogue.
fn stage_font(dir: &Path) -> io::Result<()> {
    let file = dir.join("zz_droplingo.rpy");
    if !file.is_file() {
        return Ok(());
    }
    if file.metadata()?.len() > 256 << 20 {
        return Err(io::Error::other("补丁文件过大。"));
    }
    let text = fs::read_to_string(&file)?;
    let patch = droplingo_core::parse_patch(&text).map_err(io::Error::other)?;
    if !patch.settings.styles().iter().any(|s| s.font == "bundled") {
        return Ok(());
    }
    let (_, body) = text.split_once('\n').unwrap();
    let (header, rows) = body.split_once("translate None strings:\n").unwrap();
    let (_, meta) = header
        .lines()
        .next()
        .unwrap()
        .split_once("# DropLingo fonts ")
        .ok_or_else(|| io::Error::other("缺少字体设置。"))?;
    let (_, orig): (serde_json::Value, String) = serde_json::from_str(meta)?;
    let portable = droplingo_core::fonts::PORTABLE_FONT;
    if orig == portable {
        return Ok(());
    }
    let font = droplingo_core::fonts::bundled_font().map_err(io::Error::other)?;
    let target = dir.join(portable);
    fs::create_dir_all(target.parent().unwrap())?;
    let data = fs::read(font)?;
    if format!("{:x}", Sha256::digest(&data))
        != "faa6c9df652116dde789d351359f3d7e5d2285a2b2a1f04a2d7244df706d5ea9"
    {
        return Err(io::Error::other("随包字体校验失败。"));
    }
    if !target.is_file() {
        File::create_new(&target)?.write_all(&data)?;
    } else if target.metadata()?.len() != data.len() as u64 || fs::read(&target)? != data {
        return Err(io::Error::other("游戏目录同名随包字体与安装包不同。"));
    }
    let header = header.replace(
        &serde_json::to_string(&orig)?,
        &serde_json::to_string(portable)?,
    );
    let body = format!("{header}translate None strings:\n{rows}");
    let staged = format!(
        "# DropLingo v1 sha256={:x}\n{body}",
        Sha256::digest(body.as_bytes())
    );
    droplingo_core::parse_patch(&staged).map_err(io::Error::other)?;
    fs::write(file, staged)
}

pub(super) fn probe(game: &Game, cancelled: &dyn Fn() -> bool) -> Result<Report, String> {
    let sdk = sdk().ok_or("未安装匹配的 Ren’Py 8.6.2 SDK，未进行隔离回放。")?;
    if cancelled() {
        return Err(CANCELLED.into());
    }
    let runtime = runtime::Runtime::prepare().map_err(|e| format!("创建隔离目录失败。{e}"))?;
    let dest = runtime.dir.join("scratch/project/game");
    // Do not recursively copy a temporary directory into itself.
    if runtime.dir.starts_with(game.directory()) {
        return Err("游戏目录包含回放临时目录。".into());
    }
    let setup = || -> io::Result<()> {
        stage(&sdk, &runtime.dir.join("sdk"), true, cancelled)?;
        let launcher = runtime.dir.join("sdk").join(WIN).join("probe.exe");
        File::create_new(launcher)?
            .write_all(include_bytes!(concat!(env!("OUT_DIR"), "/probe.exe")))?;
        stage(game.directory(), &dest, false, cancelled)?;
        stage_font(&dest)?;
        File::create_new(runtime.dir.join("launch.py"))?.write_all(LAUNCH.as_bytes())?;
        File::create_new(dest.join("droplingo_render_probe.rpy"))?.write_all(PROBE.as_bytes())
    };
    setup().map_err(|e| format!("准备隔离副本失败。{e}"))?;
    if cancelled() {
        return Err(CANCELLED.into());
    }
    let (runner, writer, reader) =
        process::launch(&runtime).map_err(|e| format!("启动隔离回放失败。{e}"))?;
    drop(writer);
    // Bounded untrusted output. The job enforces a timeout even on a full pipe.
    let output = thread::spawn(move || {
        let mut bytes = Vec::new();
        reader.take(4 << 20).read_to_end(&mut bytes)?;
        Ok::<_, io::Error>(bytes)
    });
    let status = runner.wait(cancelled);
    drop(runner);
    let bytes = output.join().map_err(|_| ERROR)?.map_err(|_| ERROR)?;
    if cancelled() {
        return Err(CANCELLED.into());
    }
    let log = String::from_utf8_lossy(&bytes);
    #[cfg(test)]
    if !status.as_ref().is_ok_and(|v| *v) {
        eprintln!(
            "isolated child failure {status:?} {}",
            log.chars().take(1200).collect::<String>()
        );
    }
    summarize(&log, status.unwrap_or(false))
}
