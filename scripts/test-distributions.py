"""Exercise both sample games in four layouts using real Ren'Py 8.6.2 files.

Run with --prepare-only for clean CLI / desktop fixtures, without game test
screens or saves. The default mode runs in a fresh target/distributions-* tree.
"""

import argparse
import json
from pathlib import Path
import runpy
import shutil
import subprocess
import sys
import tempfile


ROOT = Path(__file__).resolve().parents[1]
TARGET = ROOT / "target"
CHECKS = runpy.run_path(str(ROOT / "scripts/test-renpy.py"))
LAYOUTS = ("source", "compiled", "archive", "mixed")

# This is a private build project containing the SDK's own archiver.rpy.
# Never copy the build helper into a fixture or a player project.
ARCHIVE = """
init 999 python:
    import json
    import os
    for destination, entries in json.loads(os.environ["FIXTURE_ARCHIVES"]).items():
        bundle = archiver.Archive(destination)
        for member, path in entries.items():
            bundle.add(member, path)
        bundle.close()
"""


def compile_sample(sdk, project, files, archives):
    game = project / "game"
    game.mkdir(parents=True)
    for name, script in files.items():
        (game / name).write_text(script, encoding="utf-8", newline="\n")
    if archives:
        shutil.copyfile(sdk / "launcher/game/archiver.rpy", game / "archiver.rpy")
        (game / "pack.rpy").write_text(ARCHIVE, encoding="utf-8")
    env = CHECKS["environment"](project / "profile")
    env["FIXTURE_ARCHIVES"] = json.dumps(archives, default=str)
    result = subprocess.run(
        [sdk / "lib/py3-windows-x86_64/python.exe", sdk / "renpy.py", project,
         "compile", "--savedir", project / "saves"],
        cwd=project, env=env, timeout=40, encoding="utf-8", capture_output=True,
        creationflags=subprocess.CREATE_NO_WINDOW,
    )
    (project / "build.log").write_text(result.stdout + result.stderr, encoding="utf-8")
    if result.returncode:
        raise RuntimeError(f"Ren'Py compilation failed in {project}\n{result.stdout}\n{result.stderr}")
    for name in files:
        if not (game / name).with_suffix(".rpyc").read_bytes().startswith(b"RENPY RPC2"):
            raise AssertionError(f"Missing RPC2 for {name}")
    for archive in archives:
        if not Path(archive).read_bytes().startswith(b"RPA-3.0 "):
            raise AssertionError(f"Missing RPA-3.0 for {archive}")


def prepare(sdk, output, game):
    print(f"Preparing {game}", flush=True)
    tests = CHECKS["TESTS"]
    source = tests / "games" / game / "game/script.rpy"
    script = source.read_text(encoding="utf-8")
    dictionary = tests / "fixtures" / CHECKS["GAMES"][game][0]
    original_name, _, original_intro, *_ = json.loads(dictionary.read_text(encoding="utf-8"))
    folders = {layout: output / game / layout / "game" for layout in LAYOUTS}
    for folder in folders.values():
        folder.mkdir(parents=True)
    shutil.copyfile(source, folders["source"] / "script.rpy")

    build = output / "_build" / game
    whole = build / "whole"
    compiled = whole / "game/script.rpyc"
    compile_sample(sdk, whole, {"script.rpy": script}, {
        str(folders["archive"] / "archive.rpa"): {"script.rpyc": compiled}
    })
    shutil.copyfile(compiled, folders["compiled"] / "script.rpyc")

    # Distinct stale strings let us prove which copy the engine and CLI used.
    # A loose script shadows the cast in the update, which shadows the base story.
    boundary = script.index("label start:")
    cast, story = script[:boundary], script[boundary:]
    mixed = folders["mixed"]
    old = build / "old"
    compile_sample(sdk, old, {
        "cast.rpy": cast.replace(original_name, "OBSOLETE_NAME"),
        "script.rpy": story.replace(original_intro, "OBSOLETE_INTRO"),
    }, {str(mixed / "base.rpa"): {"script.rpyc": old / "game/script.rpyc"}})
    live = build / "live"
    compile_sample(sdk, live, {"cast.rpy": cast, "script.rpy": story}, {
        str(mixed / "patch.rpa"): {
            "cast.rpyc": old / "game/cast.rpyc",
            "script.rpyc": live / "game/script.rpyc",
        }
    })
    for filename in ("cast.rpy", "cast.rpyc"):
        shutil.copyfile(live / "game" / filename, mixed / filename)


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sdk", type=Path, default=ROOT / ".tools/renpy-8.6.2-sdk")
    parser.add_argument("--cli", type=Path, default=TARGET / "debug/droplingo.exe")
    parser.add_argument("--prepare-only", action="store_true")
    parser.add_argument("--output", type=Path, help="A new directory under target/")
    args = parser.parse_args()
    sdk = args.sdk.resolve(strict=True)
    TARGET.mkdir(exist_ok=True)
    if args.output:
        output = args.output.resolve()
        if not output.is_relative_to(TARGET):
            parser.error("Use a new directory below target/")
        output.mkdir(parents=True)
    else:
        output = Path(tempfile.mkdtemp(dir=TARGET, prefix="distributions-"))
    print(output, flush=True)
    for game in CHECKS["GAMES"]:
        prepare(sdk, output, game)
    if args.prepare_only:
        return
    cli = args.cli.resolve(strict=True)
    for game in CHECKS["GAMES"]:
        for layout in LAYOUTS:
            print(f"Checking {game}/{layout}", flush=True)
            project = output / "_runs" / layout / game
            shutil.copytree(output / game / layout, project)
            CHECKS["verify_cycle"](sdk, cli, project, layout)
    paths = len(CHECKS["GAMES"]) * len(LAYOUTS) * len(CHECKS["STAGES"]) * 2
    print(f"All {paths} distribution paths passed.")


if __name__ == "__main__":
    main()
