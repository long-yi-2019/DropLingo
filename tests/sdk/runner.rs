//! Shared offline launcher for Windows-only, hand-written engine fixtures.
use std::{
    env, fs,
    os::windows::process::CommandExt,
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

pub fn run(project: &Path, version: &str, args: &[&str]) -> String {
    let sdk =
        Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../.tools/renpy-{version}-sdk"));
    let python = if version.starts_with("7.") {
        "py2"
    } else {
        "py3"
    };
    let mut command = Command::new(sdk.join(format!("lib/{python}-windows-x86_64/python.exe")));
    for (key, _) in env::vars_os() {
        if ["RENPY_", "DROPLINGO_", "OPENAI_", "PYTHON", "SDL_"]
            .iter()
            .any(|prefix| key.to_string_lossy().starts_with(prefix))
        {
            command.env_remove(key);
        }
    }
    for key in [
        "APPDATA",
        "LOCALAPPDATA",
        "USERPROFILE",
        "HOME",
        "TMP",
        "TEMP",
        "RENPY_PATH_TO_SAVES",
    ] {
        let path = project.join("profile").join(key);
        fs::create_dir_all(&path).unwrap();
        command.env(key, path);
    }
    let output_file = project.join("engine.log");
    let log = fs::File::create(&output_file).unwrap();
    let mut child = command
        .creation_flags(0x08000000)
        .env("SDL_VIDEODRIVER", "dummy")
        .env("SDL_VIDEO_DRIVER", "dummy")
        .env("SDL_AUDIODRIVER", "dummy")
        .env("RENPY_DISABLE_SOUND", "1")
        .env("RENPY_TEST_READONLY_COMMON", "1")
        .env("RENPY_DISABLE_BACKUPS", "I take responsibility for this.")
        .env("PYTHONIOENCODING", "utf-8")
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .env("PYTHONNOUSERSITE", "1")
        .current_dir(project)
        .arg(sdk.join("renpy.py"))
        .arg(project)
        .args(args)
        .arg("--savedir")
        .arg(project.join("saves"))
        .stdout(log.try_clone().unwrap())
        .stderr(log)
        .spawn()
        .unwrap();
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if start.elapsed() > Duration::from_secs(90) {
            child.kill().unwrap();
            let _ = child.wait();
            let log = fs::read_to_string(project.join("log.txt")).unwrap_or_default();
            panic!("Ren'Py {version} timed out.\n{log}");
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let logs = String::from_utf8_lossy(&fs::read(output_file).unwrap()).into_owned();
    if !status.success() {
        let traceback = fs::read_to_string(project.join("traceback.txt")).unwrap_or_default();
        panic!("Ren'Py {version} exited with {status}.\n{logs}\n{traceback}");
    }
    logs
}
