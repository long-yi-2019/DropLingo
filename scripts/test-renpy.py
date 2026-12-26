"""Check both sample games with the Windows Ren'Py SDK, offline and headless.

Run python scripts/test-renpy.py after cargo build, or supply --cli and --sdk.
Each run keeps logs, screenshots and isolated saves under target/sdk-*/.
"""

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


ROOT = Path(__file__).resolve().parents[1]
TESTS = ROOT / "tests"
PATCH = Path("game/zz_droplingo.rpy")
COMPILED = PATCH.with_suffix(".rpyc")
GAMES = {
    "hello": ("zh.json", "Alex", "mana", 10, ["academy", "home"]),
    "japanese": ("ja-zh.json", "Haru", "tickets", 1, ["train", "station"]),
}
REVISIONS = {
    "hello": {"You have [mana] Mana.\nReady?": "你还剩 [mana] 点魔力。\n出发吗？"},
    "japanese": {"切符はあと [tickets] 枚。\n乗る？": "手里还有 [tickets] 张票。\n要上车吗？"},
}
STAGES = ("original", "translated", "updated", "restored")


def expected(game, stage, pairs):
    _, guest, counter, initial, routes = GAMES[game]
    # Both hand-authored dictionaries list the ten lines in script order.
    name_a, name_b, intro, greeting, tagged, question, first, second, end_a, end_b = (
        pairs.values() if stage in ("translated", "updated") else pairs.keys()
    )
    return dict(
        stage=stage,
        previous=STAGES[STAGES.index(stage) - 1] if stage != "original" else None,
        names=[name_a, name_b],
        intro=intro,
        greeting=greeting.replace("[guest]", guest),
        tagged=tagged,
        question=question.replace(f"[{counter}]", str(initial)),
        choices=[first, second],
        endings=[end_a, end_b],
        routes=routes,
        counter=counter,
        counts=[0, initial],
    )


def environment(profile):
    env = {
        k: v for k, v in os.environ.items()
        if not k.startswith(("RENPY_", "DROPLINGO_", "OPENAI_", "PYTHON", "SDL_"))
    }
    for key in ("APPDATA", "LOCALAPPDATA", "USERPROFILE", "HOME",
                "TMP", "TEMP", "RENPY_PATH_TO_SAVES"):
        env[key] = str(profile / key)
        Path(env[key]).mkdir(parents=True)
    env.update(
        SDL_VIDEODRIVER="dummy", SDL_VIDEO_DRIVER="dummy", SDL_AUDIODRIVER="dummy",
        RENPY_DISABLE_SOUND="1", RENPY_TEST_READONLY_COMMON="1",
        RENPY_DISABLE_BACKUPS="I take responsibility for this.",
        PYTHONIOENCODING="utf-8", PYTHONDONTWRITEBYTECODE="1", PYTHONNOUSERSITE="1",
    )
    return env


def play(sdk, project, env, stage, pairs):
    print(f"{project.name} / {stage}", flush=True)
    test = project / "game" / "testcases.rpy"
    shutil.copyfile(TESTS / "sdk" / test.name, test)
    python = sdk / "lib" / "py3-windows-x86_64" / "python.exe"
    result = subprocess.run(
        [python, sdk / "renpy.py", project, "test", "--nopersist", "--report-detailed",
         "--savedir", project / "saves"],
        cwd=project, capture_output=True, encoding="utf-8", timeout=40,
        creationflags=subprocess.CREATE_NO_WINDOW,
        env=dict(env, SDK_EXPECTED=json.dumps(expected(project.name, stage, pairs))),
    )
    (project / f"{stage}.log").write_text(result.stdout + result.stderr, encoding="utf-8")
    # Also check for both actual saves, so an empty or skipped run cannot pass.
    if result.returncode or not all(
        any((project / "saves").glob(f"{stage}-{branch}-*.save")) for branch in (0, 1)
    ):
        print(result.stdout, result.stderr, flush=True)
        raise RuntimeError(f"{stage}: both branches must pass")
    for line in result.stdout.splitlines():
        if "Test cases :" in line or "Assertions :" in line:
            print(line, flush=True)
    test.unlink()
    test.with_suffix(".rpyc").unlink(missing_ok=True)


def snapshot(project):
    # Only the CLI's source and compiled patch may change between engine runs.
    return {
        path.relative_to(project): path.read_bytes()
        for folder in (project / "game", project / "saves")
        for path in folder.rglob("*")
        if path.is_file() and path.relative_to(project) not in (PATCH, COMPILED)
    }


def command(cli, env, project, operation, *args):
    before = snapshot(project)
    result = subprocess.run(
        [cli, operation, project, *args], cwd=project, env=env, timeout=30,
        capture_output=True, encoding="utf-8", creationflags=subprocess.CREATE_NO_WINDOW,
    )
    after = snapshot(project)
    for path in before.keys() | after.keys():
        if before.get(path) != after.get(path):
            raise AssertionError(f"{operation} modified {path}")
    if result.returncode:
        raise RuntimeError(f"{operation} failed: {result.stderr}")
    return json.loads(result.stdout)


def verify_cycle(sdk, cli, project, layout="source"):
    """Check the same contract for source, compiled and archived test copies."""
    game = project.name
    env = environment(project / "profile")
    dictionary = TESTS / "fixtures" / GAMES[game][0]
    pairs = json.loads(dictionary.read_text(encoding="utf-8"))
    originals = snapshot(project)
    scan = command(cli, env, project, "scan")
    counts = {"source": (0, 0), "compiled": (0, 1), "archive": (1, 1), "mixed": (2, 1)}
    if (scan.get("archives"), scan.get("compiled")) != counts[layout]:
        raise AssertionError(f"Unexpected distribution counts at {project}: {scan}")
    # File names and ordering may differ in split archives. Require all ten
    # original keys, with the same kinds and speakers, exactly once each.
    roles = [
        ("character", "a"), ("character", "b"), ("narration", None),
        ("dialogue", "a"), ("dialogue", "b"), ("dialogue", "a"),
        ("choice", None), ("choice", None), ("dialogue", "b"), ("dialogue", "a"),
    ]
    wanted = dict(zip(pairs, roles, strict=True))
    entries = scan["entries"]
    actual = {item["source"]: (item["kind"], item["speaker"]) for item in entries}
    if (scan["installed"] or scan["count"] != len(wanted) or len(entries) != len(wanted)
            or actual != wanted or any(not e["file"] or e["line"] < 1 for e in entries)):
        raise AssertionError(f"Unexpected scan result at {project}: {scan}")
    play(sdk, project, env, "original", pairs)
    patch = project / PATCH
    compiled = project / COMPILED
    for stage in ("translated", "updated"):
        if stage == "updated":
            pairs.update(REVISIONS[game])
            dictionary = project / "revision.json"
            dictionary.write_text(json.dumps(pairs, ensure_ascii=False), encoding="utf-8")
        result = command(cli, env, project, "translate", "--target", "zh-CN", "--dictionary", dictionary)
        if result["count"] != len(wanted) or not patch.is_file() or compiled.exists():
            raise AssertionError(f"{stage}: unexpected translation count, missing patch or stale .rpyc")
        play(sdk, project, env, stage, pairs)
        if not compiled.is_file() or not command(cli, env, project, "scan")["installed"]:
            raise AssertionError(f"{stage}: missing or unrecognized compiled patch")
    command(cli, env, project, "uninstall")
    if patch.exists() or compiled.exists() or command(cli, env, project, "scan")["installed"]:
        raise AssertionError("Uninstall left an active patch behind")
    play(sdk, project, env, "restored", pairs)
    for path, data in originals.items():
        if (project / path).read_bytes() != data:
            raise AssertionError(f"Original distribution changed: {path}")


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sdk", type=Path, default=ROOT / ".tools" / "renpy-8.6.2-sdk")
    parser.add_argument("--cli", type=Path, default=ROOT / "target" / "debug" / "droplingo.exe")
    args = parser.parse_args()
    cli = args.cli.resolve(strict=True)
    sdk = args.sdk.resolve(strict=True)
    (ROOT / "target").mkdir(exist_ok=True)
    run = Path(tempfile.mkdtemp(prefix="sdk-", dir=ROOT / "target"))
    print(run, flush=True)
    for game in GAMES:
        project = run / game
        script = project / "game" / "script.rpy"
        script.parent.mkdir(parents=True)
        shutil.copyfile(TESTS / "games" / game / "game" / script.name, script)
        verify_cycle(sdk, cli, project)
    print(f"All {len(GAMES) * len(STAGES) * 2} Ren'Py paths passed.")


if __name__ == "__main__":
    main()
