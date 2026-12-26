"""Build and verify a Windows x64 portable ZIP from the CLI and desktop releases."""
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import tempfile
from zipfile import ZIP_DEFLATED, ZipFile
from prepare_worker import FILES, RUNTIME, prepare
from replay.sdk import files as replay_files
from third_party import notices, verify_notices

ROOT = Path(__file__).resolve().parents[1]
EXE = ROOT / "target/release/droplingo.exe"
DESKTOP = ROOT / "apps/desktop/src-tauri"
PROJECT_LICENSES = ("LICENSE", "PATCH-EXCEPTION.txt")
SAMPLES = (
    "tests/games/hello/game/script.rpy",
    "tests/games/japanese/game/script.rpy",
    "tests/fixtures/zh.json",
    "tests/fixtures/ja-zh.json",
)


def configured_version():
    return json.loads((DESKTOP / "tauri.conf.json").read_bytes())["version"]


def release_name(cli, version):
    number = r"(?:0|[1-9][0-9]*)"
    if not re.fullmatch(rf"{number}\.{number}\.{number}(?:-rc\.{number})?", version):
        raise ValueError("Expected a release or release candidate version")
    if cli != f"DropLingo {version}":
        raise ValueError("Desktop and CLI versions must match")
    return f"DropLingo-{version}-windows-x64.zip"


def desktop_version(path):
    # Tauri writes the full SemVer string into ProductVersion. A stale desktop
    # binary can otherwise slip through a check of the source config alone.
    shell = Path(os.environ["SystemRoot"]) / "System32/WindowsPowerShell/v1.0/powershell.exe"
    return subprocess.check_output([
        shell, "-NoProfile", "-NonInteractive", "-Command",
        "[Diagnostics.FileVersionInfo]::GetVersionInfo($env:DROPLINGO_DESKTOP_FILE).ProductVersion",
    ], env={**os.environ, "DROPLINGO_DESKTOP_FILE": str(path)}, encoding="ascii", timeout=15).strip()


def check_x64(binary):
    header = int.from_bytes(binary[60:64], "little")
    if binary[:2] != b"MZ" or binary[header:header + 6] != b"PE\0\0\x64\x86":
        raise ValueError("Expected a Windows x64 executable")


def sources():
    # Exact names only, including the SDK whose complete file tree is pinned.
    sdk = ROOT / ".tools/renpy-8.6.2-sdk"
    files = {name: DESKTOP / "target/release" / name for name in ("DropLingo.exe", "WebView2Loader.dll")}
    files["cli/droplingo.exe"] = EXE
    files.update({name: ROOT / name for name in PROJECT_LICENSES})
    files.update({"assets/fonts/" + n: ROOT / "assets/fonts" / n for n in ("NotoSansSC-Regular.otf", "OFL.txt")})
    files.update({"replay/sdk/" + n: sdk / n for n in replay_files(sdk)})
    files.update({"worker/" + n: RUNTIME / n for n in FILES})
    files.update({n: ROOT / n for n in SAMPLES})
    for game in ("hello", "japanese"):
        for member in ("compiled/game/script.rpyc", "archive/game/archive.rpa",
                       "mixed/game/base.rpa", "mixed/game/patch.rpa",
                       "mixed/game/cast.rpy", "mixed/game/cast.rpyc"):
            files[f"tests/releases/{game}/{member}"] = ROOT / "target/v03-fixtures" / game / member
    return files


def verify_inventory(bundle, allowed):
    names = set()
    for entry in bundle.infolist():
        name = entry.filename
        if entry.orig_filename != name or stat.S_ISLNK(entry.external_attr >> 16) or name in names:
            raise ValueError(f"Invalid release inventory member: {name}")
        names.add(name)
    # verify_notices reconstructs the exact notice set and checks every byte.
    payload = {n for n in names if n != "THIRD_PARTY_NOTICES.txt" and not n.startswith("licenses/")}
    if payload != allowed:
        raise ValueError(f"Unexpected release inventory: {sorted(payload ^ allowed)[:5]}")
    for name in PROJECT_LICENSES:
        expected = (ROOT / name).read_bytes()
        if not expected.strip() or name not in names or bundle.read(name) != expected:
            raise ValueError(f"Missing or altered DropLingo license file: {name}")
    verify_notices(bundle)


def digest_file(stream):
    digest = hashlib.sha256()
    for chunk in iter(lambda: stream.read(1024 * 1024), b""):
        digest.update(chunk)
    return digest.hexdigest()


def main():
    prepare()
    version = subprocess.check_output([EXE, "--version"], encoding="utf-8").strip()
    name = release_name(version, configured_version())
    guide = (ROOT / "docs/guide.md").read_text(encoding="utf-8")
    output = ROOT / "dist"
    output.mkdir(exist_ok=True)
    inputs = sources()
    licenses = notices(inputs["WebView2Loader.dll"])
    with tempfile.TemporaryDirectory(dir=ROOT / "target") as temp:
        archive = Path(temp) / name
        with ZipFile(archive, "w", compression=ZIP_DEFLATED) as bundle:
            for member, path in inputs.items():
                bundle.write(path, member)
            for member, data in licenses.items():
                bundle.writestr(member, data)
            bundle.writestr("README.md", guide)
        with archive.open("rb") as stream:
            digest = digest_file(stream)
        checksum = Path(temp) / (name + ".sha256")
        checksum.write_text(f"{digest}  {name}\n", encoding="ascii", newline="\n")
        subprocess.run([sys.executable, ROOT / "scripts/test-package.py", archive], check=True)
        archive.replace(output / name)
        checksum.replace(output / checksum.name)
    print(f"{name}  {(output / name).stat().st_size} bytes  SHA-256 {digest}")


if __name__ == "__main__":
    main()
