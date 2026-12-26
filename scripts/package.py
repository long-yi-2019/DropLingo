"""Build and verify a Windows x64 portable ZIP from the CLI and desktop releases."""
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile
from zipfile import ZIP_DEFLATED, ZipFile
from prepare_worker import FILES, RUNTIME, prepare
from replay.sdk import files as replay_files

ROOT = Path(__file__).resolve().parents[1]
EXE = ROOT / "target/release/droplingo.exe"
DESKTOP = ROOT / "apps/desktop/src-tauri"
SAMPLES = (
    "tests/games/hello/game/script.rpy",
    "tests/games/japanese/game/script.rpy",
    "tests/fixtures/zh.json",
    "tests/fixtures/ja-zh.json",
)


def main():
    prepare()
    binary = EXE.read_bytes()
    header = int.from_bytes(binary[60:64], "little")
    if binary[:2] != b"MZ" or binary[header:header + 6] != b"PE\0\0\x64\x86":
        raise ValueError("Expected a Windows x64 executable")
    version = subprocess.check_output([EXE, "--version"], encoding="utf-8").strip()
    match = re.fullmatch(r"DropLingo (\d+\.\d+\.\d+)", version)
    if not match:
        raise ValueError("Unexpected CLI version")
    config = json.loads((DESKTOP / "tauri.conf.json").read_text(encoding="utf-8"))
    if config["version"] != match[1]:
        raise ValueError("Desktop and CLI versions must match")
    readme, marker, _ = (ROOT / "README.md").read_text(encoding="utf-8").partition(
        "<!-- source-only -->"
    )
    if not marker:
        raise ValueError("README is missing the source-only boundary")
    output = ROOT / "dist"
    output.mkdir(exist_ok=True)
    name = f"DropLingo-{match[1]}-windows-x64.zip"
    with tempfile.TemporaryDirectory(dir=ROOT / "target") as temp:
        archive = Path(temp) / name
        with ZipFile(archive, "w", compression=ZIP_DEFLATED) as bundle:
            for native in ("DropLingo.exe", "WebView2Loader.dll"):
                bundle.write(DESKTOP / "target/release" / native, native)
            bundle.writestr("cli/droplingo.exe", binary)
            for filename in ("NotoSansSC-Regular.otf", "OFL.txt"):
                bundle.write(ROOT / "assets/fonts" / filename, "assets/fonts/" + filename)
            sdk = ROOT / ".tools" / "renpy-8.6.2-sdk"
            for filename in replay_files(sdk):
                bundle.write(sdk / filename, "replay/sdk/" + filename)
            for filename in FILES:
                bundle.write(RUNTIME / filename, "worker/" + filename)
            bundle.writestr("README.md", readme.rstrip() + "\n")
            for sample in SAMPLES:
                bundle.write(ROOT / sample, sample)
            # Include only our named sample files, never test tooling, saves or logs.
            for game in ("hello", "japanese"):
                for member in ("compiled/game/script.rpyc", "archive/game/archive.rpa",
                               "mixed/game/base.rpa", "mixed/game/patch.rpa",
                               "mixed/game/cast.rpy", "mixed/game/cast.rpyc"):
                    bundle.write(ROOT / "target/v03-fixtures" / game / member,
                                 f"tests/releases/{game}/{member}")
        subprocess.run([sys.executable, ROOT / "scripts/test-package.py", archive], check=True)
        digest = hashlib.sha256(archive.read_bytes()).hexdigest()
        checksum = Path(temp) / (name + ".sha256")
        checksum.write_text(f"{digest}  {name}\n", encoding="ascii", newline="\n")
        archive.replace(output / name)
        checksum.replace(output / checksum.name)
    print(f"{name}  {(output / name).stat().st_size} bytes  SHA-256 {digest}")


if __name__ == "__main__":
    main()
