"""Smoke-test a Windows release in an isolated folder without a model account."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
from zipfile import ZipFile
import package

ROOT = Path(__file__).resolve().parents[1]


def check(archive):
    with tempfile.TemporaryDirectory(dir=ROOT / "target", prefix="离线验收 ") as tmp:
        root = Path(tmp)
        with archive.open("rb") as stream:
            checksum = archive.with_suffix(".zip.sha256")
            expected = f"{package.digest_file(stream)}  {archive.name}\n".encode()
            if not checksum.is_file() or checksum.read_bytes() != expected:
                raise ValueError("Missing or incorrect SHA-256 checksum or file name")
            target = package.configured_version()
            if archive.name != package.release_name(f"DropLingo {target}", target):
                raise ValueError("Release name must match configured version")
            with ZipFile(stream) as bundle:
                package.verify_inventory(bundle, set(package.sources()) | {"README.md"})
                for member in ("DropLingo.exe", "cli/droplingo.exe"):
                    package.check_x64(bundle.read(member))
                bundle.extractall(root)
        env = {k: v for k, v in os.environ.items() if not k.startswith("DROPLINGO_")}
        # In particular, don't rely on the developer's MinGW / Rust DLLs.
        env["PATH"] = str(Path(os.environ["SystemRoot"]) / "System32")
        exe = root / "cli/droplingo.exe"
        from replay.sdk import files as replay_files
        replay_files(root / "replay/sdk")
        if package.desktop_version(root / "DropLingo.exe") != target:
            raise RuntimeError("Desktop executable version mismatch")
        guide = (ROOT / "docs/guide.md").read_text(encoding="utf-8")
        if (root / "README.md").read_text(encoding="utf-8") != guide:
            raise RuntimeError("The portable README must match the offline player guide")
        for name, expected in (
            ("NotoSansSC-Regular.otf", "faa6c9df652116dde789d351359f3d7e5d2285a2b2a1f04a2d7244df706d5ea9"),
            ("OFL.txt", "6a73f9541c2de74158c0e7cf6b0a58ef774f5a780bf191f2d7ec9cc53efe2bf2"),
        ):
            asset = root / "assets/fonts" / name
            if not asset.is_file() or hashlib.sha256(asset.read_bytes()).hexdigest() != expected:
                raise RuntimeError(f"Missing or invalid font asset {name}")

        def run(*args):
            return subprocess.run([exe, *args], cwd=root, capture_output=True, check=True,
                                  env=env, timeout=10, encoding="utf-8").stdout

        version = run("--version").strip()
        if package.release_name(version, target) != archive.name or f"`{version}`" not in guide:
            raise RuntimeError("CLI, ZIP name or player guide version mismatch")
        print("PASS SHA-256, release inventory, licenses, x64, desktop and CLI version")
        for name, filename in (("hello", "zh.json"), ("japanese", "ja-zh.json")):
            project = root / "tests" / "games" / name
            script = project / "game" / "script.rpy"
            original = script.read_bytes()
            before = json.loads(run("scan", project))
            if before["installed"] or before["count"] != 10:
                raise RuntimeError(f"Unexpected initial state: {name}")
            dictionary = root / "tests" / "fixtures" / filename
            result = json.loads(run("translate", project, "--dictionary", dictionary))
            patch = project / "game" / "zz_droplingo.rpy"
            if result["count"] != 10 or not patch.is_file():
                raise RuntimeError(f"Patch not installed: {name}")
            run("uninstall", project)
            if patch.exists() or original != script.read_bytes():
                raise RuntimeError(f"Uninstall failed: {name}")
            print(f"PASS {version} / {name} / scan, translate, uninstall")
            for layout, counts in (("compiled", (0, 1)), ("archive", (1, 1)), ("mixed", (2, 1))):
                copy = root / "tests/releases" / name / layout
                def snapshot():
                    return {p.name: p.read_bytes() for p in (copy / "game").iterdir()}
                originals = snapshot()
                scan = json.loads(run("scan", copy))
                if scan["count"] != 10 or (scan["archives"], scan["compiled"]) != counts:
                    raise RuntimeError(f"Unexpected scan: {copy}")
                result = json.loads(run("translate", copy, "--dictionary", dictionary))
                if result["count"] != 10 or not (copy / "game/zz_droplingo.rpy").is_file():
                    raise RuntimeError(f"Missing patch: {copy}")
                run("uninstall", copy)
                if originals != snapshot():
                    raise RuntimeError(f"Original distribution changed: {copy}")
                print(f"PASS {version} / {name} / {layout}")

        # Incomplete portable copies must not consult PATH or the game for
        # Python. Removing a verified patch still works without the helper.
        run("translate", copy, "--dictionary", dictionary)
        (root / "worker").rename(root / "missing-worker")
        result = subprocess.run([exe, "scan", copy], cwd=root, env=env, timeout=10,
                                encoding="utf-8", capture_output=True)
        if not result.returncode or "完整解压" not in result.stderr:
            raise RuntimeError("Missing runtime should block the scan")
        run("uninstall", copy)
        if originals != snapshot():
            raise RuntimeError("Uninstall depends on the helper")
        print("PASS incomplete bundle / blocked scan, independent uninstall")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    check(parser.parse_args().archive.resolve())
