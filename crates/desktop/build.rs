//! The SDK's stock Windows executable does not support relocation into
//! AppContainer. Build a tiny, ASLR-compatible host for its embedding API.
use std::{env, path::PathBuf, process::Command};

fn main() {
    let source = "../../scripts/replay/bootstrap.rs";
    println!("cargo:rerun-if-changed={source}");
    if env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }
    let dest = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("probe.exe");
    let status = Command::new(env::var_os("RUSTC").unwrap())
        .args([
            "--edition=2021",
            "-C",
            "opt-level=s",
            "-C",
            "strip=symbols",
            "--target",
        ])
        .arg(env::var_os("TARGET").unwrap())
        .arg(source)
        .arg("-o")
        .arg(dest)
        .status()
        .expect("building the isolated Ren'Py host");
    assert!(status.success(), "unable to build the replay host");
}
