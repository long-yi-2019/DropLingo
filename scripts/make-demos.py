"""Build two local Windows playtests from the SDK, using only offline dictionaries.

Run after cargo build --release. Existing output is never overwritten. Use --check-only
to replay the executables in disposable copies without touching player data.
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
SDK = ROOT / ".tools/renpy-8.6.2-sdk"
OUT = ROOT / "dist/playtest"
CLI = ROOT / "target/release/droplingo.exe"
CHECKS = runpy.run_path(str(ROOT / "scripts/test-renpy.py"))
DEMOS = {
    "hello": ("SilverMoon", "Silver Moon Academy", "银月学院", "Start", "Quit",
              "#163453", "#67b4ca", "#ffe6a6"),
    "japanese": ("NightTrain", "夜行列車", "夜班列车", "はじめる", "終了",
                 "#322645", "#ac5970", "#ffc296"),
}

# Only the game script contributes translation entries. The shell follows
# the active translation of the first character's name, including after removal.
UI = """
define config.screen_width = 960
define config.screen_height = 540
define config.save_directory = "DropLingo-%s"
define config.name = "%s"
define config.developer = False
define demo_original = "%s"
define demo_labels = ("%s", "%s", "%s")
define demo_zh = ("%s", "开始游戏", "退出")
define demo_sky = "%s"
define demo_horizon = "%s"
define demo_light = "%s"
define demo_sun = "●"
define demo_next = "▶"

label main_menu:
    call screen main_menu
    return

screen landscape():
    add Solid(demo_sky)
    for n in range(20):
        add Solid(demo_horizon) ypos (16 * n) ysize 17 alpha (n / 20.0)
    text demo_sun font "DejaVuSans.woff2" size 160 color demo_light xcenter 721 ycenter 157
    for n, h in enumerate((42, 78, 62, 104, 58, 71, 88, 37, 45, 75, 51, 33, 55, 76, 71, 42, 62, 47, 92, 75)):
        add Solid(demo_sky) pos (48 * n, 320 - h) xysize (49, h)
        for ix in range(n %% 4):
            add Solid(demo_light) pos (48 * n + 11 * ix + 9, 334 - h) xysize (5, 8)
    add Solid("#101928") ypos 320
    add Solid(demo_light) ypos 320 ysize 3

style demo_button:
    background Solid("#223447")
    hover_background Solid("#415672")
    padding (28, 12)
    xminimum 165
style demo_button_text:
    color "#ffffff"
    hover_color demo_light
    size 27
    xalign 0.5

screen main_menu():
    $ labels = demo_labels if renpy.translate_string(demo_original) == demo_original else demo_zh
    use landscape
    text labels[0] size 44 color "#ffffff" pos (70, 120)
    hbox:
        pos (70, 397)
        spacing 20
        style_prefix "demo"
        textbutton labels[1] action Start()
        textbutton labels[2] action Quit(confirm=False)

screen say(who, what):
    use landscape
    if who is not None:
        text who id "who" pos (70, 349) size 26 color demo_light
    text what id "what" pos (70, 398) xmaximum 830 size 31 color "#ffffff"
    text demo_next font "DejaVuSans.woff2" size 17 pos (894, 485) color demo_light

screen choice(items):
    use landscape
    vbox:
        style_prefix "demo"
        align (0.5, 0.9)
        spacing 12
        for index, item in enumerate(items):
            textbutton item.caption action item.action id ("option%%d" %% index) xsize 520
"""


def command(exe, env, action, *opts):
    result = subprocess.run([CLI, action, exe, *opts], env=env, check=True,
                            stdout=subprocess.PIPE, encoding="utf-8", timeout=30)
    return json.loads(result.stdout)


def build(game, exe, env, fixture, distribution=False):
    folder = exe.parent
    folder.mkdir(parents=True)
    for part in ("renpy", "lib/py3-windows-x86_64", "lib/python3.12", "sdk-fonts"):
        shutil.copytree(SDK / part, folder / part, ignore=shutil.ignore_patterns("__pycache__"))
    shutil.copyfile(SDK / "LICENSE.txt", folder / "LICENSE.txt")
    shutil.copyfile(SDK / "renpy.py", exe.with_suffix(".py"))
    shutil.copyfile(SDK / "renpy.exe", exe)
    (folder / "lib/py3-windows-x86_64/renpy.exe").rename(folder / "lib/py3-windows-x86_64" / exe.name)
    (folder / "game").mkdir()
    name, title, zh, start, quit_label, *palette = DEMOS[game]
    first = next(iter(json.loads(fixture.read_text(encoding="utf-8"))))
    ui = UI % (name + ("-v03" if distribution else ""), title, first, title, start, quit_label, zh, *palette)
    if distribution:
        layout = "archive" if game == "hello" else "mixed"
        files = ("archive.rpa",) if game == "hello" else ("base.rpa", "patch.rpa", "cast.rpy", "cast.rpyc")
        for filename in files:
            path = ROOT / "target/v03-fixtures" / game / layout / "game" / filename
            shutil.copyfile(path, folder / "game" / filename)
        compile_ui = runpy.run_path(str(ROOT / "scripts/test-distributions.py"))["compile_sample"]
        with tempfile.TemporaryDirectory(dir=ROOT / "target") as work:
            compile_ui(SDK, Path(work), {"ui.rpy": ui}, {})
            shutil.copyfile(Path(work) / "game/ui.rpyc", folder / "game/ui.rpyc")
    else:
        shutil.copyfile(ROOT / "tests/games" / game / "game/script.rpy", folder / "game/script.rpy")
        (folder / "game/ui.rpy").write_text(ui, encoding="utf-8")
    command(exe, env, "translate", "--dictionary", fixture)


def play(exe, game, env, stage):
    folder = exe.parent
    fixture = ROOT / "tests/fixtures" / CHECKS["GAMES"][game][0]
    expected = CHECKS["expected"](game, stage, json.loads(fixture.read_text(encoding="utf-8")))
    if stage == "restored":
        expected["previous"] = "translated"
    # Keep the shared assertions, using the actual shipping screens throughout.
    tests = (ROOT / "tests/sdk/testcases.rpy").read_text(encoding="utf-8")
    expected["start"] = "开始游戏" if stage == "translated" else DEMOS[game][3]
    tests = "define config.gl_enable = False\ninit python:\n" + tests.split("init python:\n", 1)[1]
    tests = tests.replace('click "Start"', 'click text (expected["start"])')
    test = folder / "game/testcases.rpy"
    test.write_text(tests, encoding="utf-8")
    print(exe.name, stage, flush=True)
    saves = folder / "saves"
    result = subprocess.run(
        [exe, folder, "test", "--nopersist", "--report-detailed", "--savedir", saves],
        cwd=folder, env=dict(env, SDK_EXPECTED=json.dumps(expected)),
        timeout=35, creationflags=subprocess.CREATE_NO_WINDOW,
    )
    test.unlink()
    test.with_suffix(".rpyc").unlink(missing_ok=True)
    if result.returncode or not all(any(saves.glob(f"{stage}-{i}-*.save")) for i in (0, 1)):
        raise RuntimeError(f"{stage} failed, see {folder}")


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check-only", action="store_true")
    parser.add_argument("--distributions", action="store_true", help="use packaged stories and compiled UI")
    args = parser.parse_args()
    work = Path(tempfile.mkdtemp(prefix="demo-", dir=ROOT / "target"))
    print(work, flush=True)
    for game, (name, *_) in DEMOS.items():
        env = CHECKS["environment"](work / game / "profile")
        fixture = ROOT / "tests/fixtures" / CHECKS["GAMES"][game][0]
        output = ROOT / "dist/playtest-v0.3" if args.distributions else OUT
        exe = output / name / (name + ".exe")
        if not args.check_only and not exe.exists():
            staging = work / "build" / name / exe.name
            build(game, staging, env, fixture, args.distributions)
            shutil.copytree(staging.parent, exe.parent)
        scan = command(exe, env, "scan")
        if args.distributions:
            counts = (1 if game == "hello" else 2, 2)
            if (scan["archives"], scan["compiled"]) != counts:
                raise AssertionError(scan)
        if not scan["installed"] or [e["source"] for e in scan["entries"]] != list(
                json.loads(fixture.read_text(encoding="utf-8"))):
            raise AssertionError(scan)
        copy = work / game / name / exe.name
        shutil.copytree(exe.parent, copy.parent, ignore=shutil.ignore_patterns("saves", "cache"))
        patch = copy.parent / CHECKS["PATCH"]
        installed = patch.read_bytes()
        command(copy, env, "uninstall")
        play(copy, game, env, "original")
        command(copy, env, "translate", "--dictionary", fixture)
        if installed != patch.read_bytes():
            raise AssertionError("Reinstalled patch differs")
        play(copy, game, env, "translated")
        command(copy, env, "uninstall")
        if patch.exists() or patch.with_suffix(".rpyc").exists():
            raise AssertionError("Uninstall left patch files")
        play(copy, game, env, "restored")
        print("Verified", exe, flush=True)


if __name__ == "__main__":
    main()
