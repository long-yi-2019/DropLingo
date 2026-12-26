"""Offline Ren'Py 8.6.2 probe for identical dialogue in distinct routes.

Only the string-table case uses a product patch. Every alternative below is
an experiment in its own generated game under target, with isolated saves.
"""

import argparse
import json
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
SDK = runpy.run_path(str(ROOT / "scripts/test-renpy.py"))

SCRIPT = """
label start:
    menu:
        "Coins":
            jump coins
        "Clothes":
            jump clothes

label coins:
    "Change?" id ask_coins
    return

label clothes:
    "Change?" id ask_clothes
    return
"""

CASES = """
define config.gl_enable = False
label main_menu:
    call screen main_menu
    return
screen main_menu():
    textbutton "Start" action Start()
screen say(who, what):
    text what id "what"
screen choice(items):
    vbox:
        for item in items:
            textbutton item.caption action item.action

init python:
    import os
    import json
    config.needs_redraw_callbacks.append(lambda: True)
    options = json.loads(os.environ["PROBE_OPTIONS"])

    def observe(branch):
        text = "".join(renpy.get_displayable("say", "what").text)
        row = [branch, text, _preferences.language, renpy.get_translation_identifier()]
        with open(options["trace"], "a", encoding="utf-8") as output:
            output.write(json.dumps(row, ensure_ascii=False) + "\\n")

testcase routes:
    parameter branch = [0, 1]
    $ _test.timeout = 3.0
    if eval (options["select"]):
        $ renpy.change_language("probe")
    if eval (options["load"]):
        $ renpy.load("branch-%d" % branch)
    else:
        click "Start"
        assert screen "choice"
        click text (["Coins", "Clothes"][branch])
    assert screen "say"
    $ observe(branch)
    if eval (options["save"]):
        $ renpy.save("branch-%d" % branch, include_screenshot=False)
    advance until screen "main_menu"
"""

TRANSLATE = """
translate probe ask_coins:
    "找零吗？"
translate probe ask_clothes:
    "换衣服吗？"
"""

FILTER = """
init python:
    def probe_text(text):
        if text == "Change?":
            return {"ask_coins":"找零吗？", "ask_clothes":"换衣服吗？"}.get(
                renpy.get_translation_identifier(), text)
        return text
    config.say_menu_text_filters.append(probe_text)
"""

ORIGINAL = ["Change?", "Change?"]
DISTINCT = ["找零吗？", "换衣服吗？"]


def play(sdk, project, env, stage, expected, *, select=False, save=False, load=False):
    trace = project / (stage + ".jsonl")
    config = json.dumps(dict(trace=str(trace), select=select, save=save, load=load))
    result = subprocess.run(
        [sdk / "lib/py3-windows-x86_64/python.exe", sdk / "renpy.py", project, "test",
         "--nopersist", "--report-detailed", "--savedir", project / "saves"],
        cwd=project, env=dict(env, PROBE_OPTIONS=config), timeout=40, capture_output=True,
        encoding="utf-8", creationflags=subprocess.CREATE_NO_WINDOW,
    )
    log = result.stdout + result.stderr
    (project / (stage + ".log")).write_text(log, encoding="utf-8")
    if expected is None:
        if result.returncode == 0 or "appears twice" not in log:
            raise AssertionError(f"Missing duplicate dialogue ID diagnostic: {log}")
        print(stage, "duplicate dialogue IDs rejected", flush=True)
        return
    if result.returncode or not trace.exists():
        raise RuntimeError(f"{stage} engine run failed: {log}")
    rows = [json.loads(s) for s in trace.read_text(encoding="utf-8").splitlines()]
    keys = ["ask_coins", "ask_clothes"]
    if project.name == "implicit":
        keys = [row[-1] for row in sorted(rows)]
        if len(set(keys)) != 2 or set(keys).intersection(["ask_coins", "ask_clothes", None]):
            raise AssertionError(f"Expected generated identifiers, got {keys}")
    wanted = [[i, expected[i], "probe" if select else None, key]
              for i, key in enumerate(keys)]
    if sorted(rows) != wanted:
        raise AssertionError(f"{stage} expected {wanted}, saw {rows}")
    print(stage, rows, flush=True)


def probe(sdk, cli, project):
    game = project / "game"
    game.mkdir(parents=True)
    env = SDK["environment"](project / "profile")
    source = game / "script.rpy"
    script = SCRIPT
    if project.name == "implicit":
        script = script.replace(" id ask_coins", "").replace(" id ask_clothes", "")
    source.write_text(script, encoding="utf-8")
    initial = source.read_bytes()
    patch = game / "zz_droplingo.rpy"
    if project.name == "product":
        dictionary = project / "translations.json"
        dictionary.write_text(json.dumps({"Change?":"换吗？", "Coins":"Coins", "Clothes":"Clothes"}), encoding="utf-8")
        scan = SDK["command"](cli, env, project, "scan")
        result = SDK["command"](cli, env, project, "translate", "--dictionary", dictionary)
        if scan["count"] != 4 or result["count"] != 3:
            raise AssertionError("Expected four occurrences but only three distinct keys")
    else:
        code = {"named": TRANSLATE, "duplicate": TRANSLATE.replace("probe", "None"),
                "filter": FILTER, "implicit": FILTER}[project.name]
        patch.write_text(code, encoding="utf-8")
    (game / "testcases.rpy").write_text(CASES, encoding="utf-8")
    if project.name == "product":
        play(sdk, project, env, "product", ["换吗？", "换吗？"], save=True)
        SDK["command"](cli, env, project, "uninstall")
        play(sdk, project, env, "uninstalled", ORIGINAL)
        play(sdk, project, env, "uninstalled-load", ORIGINAL, load=True)
    elif project.name == "named":
        play(sdk, project, env, "named-default", ORIGINAL)
        play(sdk, project, env, "named-selected", DISTINCT, select=True)
    elif project.name == "duplicate":
        play(sdk, project, env, "duplicate", None)
    elif project.name == "implicit":
        play(sdk, project, env, "implicit", ORIGINAL)
    else:
        play(sdk, project, env, "filter", DISTINCT, save=True)
        # Experiment only. Discard exactly the helper script generated above.
        patch.unlink()
        patch.with_suffix(".rpyc").unlink(missing_ok=True)
        play(sdk, project, env, "filter-removed", ORIGINAL)
        play(sdk, project, env, "filter-removed-load", ORIGINAL, load=True)
    if source.read_bytes() != initial:
        raise AssertionError("Probe modified the source script")


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sdk", type=Path, default=ROOT / ".tools/renpy-8.6.2-sdk")
    parser.add_argument("--cli", type=Path, default=ROOT / "target/debug/droplingo.exe")
    args = parser.parse_args()
    sdk, cli = args.sdk.resolve(strict=True), args.cli.resolve(strict=True)
    run = Path(tempfile.mkdtemp(prefix="context-patch-", dir=ROOT / "target"))
    print(run, flush=True)
    for name in ["product", "named", "filter", "implicit", "duplicate"]:
        probe(sdk, cli, run / name)


if __name__ == "__main__":
    main()
