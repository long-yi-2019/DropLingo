"""Offline checks on disposable, reviewed source projects, using the installed SDK.

Ace in Another World, Anigrams Productions, CC BY 4.0 (code MIT).
Source commit 4b7e589e5795c4aa55a7967c47dbb3317f4cb245 at
https://github.com/cera-white/ace-in-another-world
The Question ships with Ren'Py 8.6.2 (see SDK LICENSE.txt and game credits).
Its Japanese localization is made the source language in a test copy only.
No binaries, archived code, saves or user config are imported.

For Ace, copy the game directory from the pinned commit to
.tools/v041/ace/ace_in_another_world/game, retaining README.md and LICENSE in
.tools/v041/ace. The independent --game question test only requires the SDK.
Use --prepare-only to create target/v041-games once for offline extraction.
Use --game ace --dictionary PATH to check an external source-to-target JSON map.
Each run creates fresh copies from upstream sources and reports changed rows.
"""
import argparse
import json
import re
import runpy
import shutil
import subprocess
import sys
import tempfile
from hashlib import sha256
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SDK = runpy.run_path(str(ROOT / "scripts/test-renpy.py"))
ACE = ROOT / ".tools/v041/ace/ace_in_another_world"
PROJECTS = ROOT / "target/v041-games"
REVIEWED = {
    "gui.rpy": "a058e6b2aa8090e2bb416bca496457295f6be5488b098baa475552bb2d077411",
    "options.rpy": "bf4ef68d65156a1d7dba3ae5b198e182d34593b110d80499d6a311b1276197d6",
    "screens.rpy": "e461954f5a74a46a8798a4bb158cb69c56b43add1ab3b3268ed011f16003289d",
    "script.rpy": "1c1e58f726d564f37eb610bb742eb21e22d5cf39712f782a31192512904fb56d",
}


def prepare(target, sdk, ace, game_name=None):
    target.mkdir(parents=True, exist_ok=False)
    for name, project in (("ace", ace), ("question", sdk / "the_question")):
        if game_name and name != game_name:
            continue
        game = project / "game"
        out = target / name / "game"
        out.mkdir(parents=True)
        for media in ("gui", "images"):
            shutil.copytree(game / media, out / media, ignore=lambda _, names: [
                n for n in names if Path(n).suffix.lower() not in ("", ".jpg", ".png", ".webp")])
        for filename, digest in REVIEWED.items():
            original = game / filename
            if name == "ace" and sha256(original.read_bytes()).hexdigest() != digest:
                raise ValueError(f"Unreviewed script: {filename}")
            if name == "ace":
                shutil.copyfile(original, out / filename)
                continue
            script = original.read_text(encoding="utf-8-sig")
            if filename != "gui.rpy":
                tl = (game / "tl/japanese" / filename).read_text(encoding="utf-8-sig")
                for a, b in re.findall(r'    # ((?:[ms] )?".+?")(?: nointeract)?\n'
                                       r'    ((?:[ms] )?".+?")(?: nointeract)?\n', tl):
                    if a not in script:
                        raise ValueError(f"Japanese script does not match {filename}")
                    script = script.replace(a, b, 1)
                for a, b in re.findall(r'    old (".*")\n    new (".*")', tl):
                    # SDK leaves one menu prompt empty. Preserve it for visibility.
                    if b != '""':
                        script = script.replace(a, b)
            else:
                script = script.replace('"DejaVuSans.ttf"', '"SourceHanSansLite.ttf"')
            (out / filename).write_text(script, encoding="utf-8")
        if name == "question":
            shutil.copyfile(sdk / "sdk-fonts/SourceHanSansLite.ttf", out / "SourceHanSansLite.ttf")
            shutil.copyfile(game / "illurock.opus", out / "illurock.opus")
            shutil.copyfile(sdk / "LICENSE.txt", target / name / "LICENSE.txt")
        else:
            for filename in ("LICENSE", "README.md"):
                shutil.copyfile(ace.parent / filename, target / name / filename)



ENDINGS = {
    "ace": [
        "Hopefully you can speedrun saving the world just as quickly as last time.",
        "You can only hope you don't run into so many distractions next time...",
    ],
    "question": ["{b}グッドエンド{/b}", "{b}バッドエンド{/b}"],
}

# Offline smoke translations. User-supplied dictionaries replace these entirely.
PROBES = {
    "ace": {
        "Start": "开始", "Welcome, lost soul.": "欢迎你，迷途的灵魂。",
        "North": "往北", "West": "往西", "Inn": "旅店", "Escape": "逃走",
        "Ignore it": "不去管它", "Move on": "继续往前", "Use fire magic": "施展火系魔法",
        "Punch him in the face": "一拳打在他脸上", "Just like that?": "就这样？",
        ENDINGS["ace"][0]: "希望你这次也能像上回那样速通，拯救世界。",
        ENDINGS["ace"][1]: "你只盼下次别再碰上这么多让人分心的事……",
    },
    "question": {
        "スタート": "开始",
        "脚を引き摺る音と資料を片付ける音で、始めて講義が終ったことに気付いた。":
            "听到脚步声和收拾资料的声音，我才发觉课已经结束了。",
        "今すぐ彼女に聞いてみよう": "现在就问她", "あとで彼女に聞いてみよう": "等会儿再问她",
        "ゲームだよ。": "游戏。", "絵の付いた物語だよ。": "有插图的故事。",
        ENDINGS["question"][0]: "{b}好结局{/b}", ENDINGS["question"][1]: "{b}坏结局{/b}",
    },
}

ROUTES = {
    "ace": [
        ["North", "Ignore it", "Inn", "Escape", "Move on", "Use fire magic",
         "Punch him in the face", "Just like that?"],
        ["West", "Investigate", "Sorry, I got lost", "Use earth magic",
         "What are you talking about?", "No, thanks", "Ask for directions",
         "Restaurant", "Help them out", "Use water magic", "Neither can I",
         "I have enough problems to deal with", "A map", "Investigate",
         "I’m here to save the girl", "Your marriage won’t last long", "I’m no knight",
         "Your kingdom needs you", "Use wind magic", "Kick him the groin", "If you say so"],
    ],
    "question": [
        ["今すぐ彼女に聞いてみよう", "絵の付いた物語だよ。"],
        ["あとで彼女に聞いてみよう"],
    ],
}

TEST = """
define config.gl_enable = False
init python:
    import json, os
    expected = json.loads(os.environ["SDK_EXPECTED"])
    config.needs_redraw_callbacks.append(lambda: True)

    def check_line():
        widget = renpy.get_displayable("say", "what")
        assert "".join(widget.text) == expected["line"], (widget.text, expected["line"])
        for paragraph in widget.get_layout().paragraph_glyphs:
            for glyph in paragraph:
                if glyph.character >= 0x3000 and glyph.glyph == 0:
                    raise AssertionError("Missing glyph %r" % chr(glyph.character))

testsuite global:
    before testcase:
        $ _test.timeout = 12.0
        $ _test.transition_timeout = 0.05
        $ _test.screenshot_directory = "screenshots/" + expected["stage"]
        if not screen "main_menu":
            run MainMenu(confirm=False)
"""


def play(sdk, project, env, stage, pairs):
    # The test uses indexes into JSON, never pastes model content into executable code.
    name = project.name
    start, line = list(PROBES[name])[:2]
    routes = [[pairs.get(s, s) for s in route] for route in ROUTES[name]]
    endings = [re.sub(r"\{/?b\}", "", pairs.get(s, s)) for s in ENDINGS[name]]
    expected = dict(stage=stage, start=pairs.get(start, start), line=pairs.get(line, line),
                    routes=routes, endings=endings)
    test = project / "game/testcases.rpy"
    body = TEST
    for n, route in enumerate(routes):
        body += f"""
testcase branch_{n}:
    click text (expected["start"])
    assert text (expected["line"]) timeout 6.0
    pause 0.4
    $ check_line()
    pause 2.0
    screenshot "first-{n}"
    $ renpy.save("{stage}-{n}", include_screenshot=False)
"""
        for i in range(len(route)):
            body += f"""
    advance until screen "choice"
    assert text (expected["routes"][{n}][{i}])
    click text (expected["routes"][{n}][{i}])
"""
        body += f"""
    advance until text (expected["endings"][{n}])
    assert text (expected["endings"][{n}])
    pause 2.0
    screenshot "ending-{n}"
    advance until screen "main_menu"
    $ renpy.load("{stage}-{n}")
    assert text (expected["line"]) timeout 6.0
    pause 0.4
    $ check_line()
"""
    test.write_text(body, encoding="utf-8")
    python = sdk / "lib/py3-windows-x86_64/python.exe"
    command = [python, sdk / "renpy.py", project, "test", "--nopersist",
               "--report-detailed", "--savedir", project / "saves"]
    result = subprocess.run(
        command, cwd=project, capture_output=True, encoding="utf-8", timeout=100,
        creationflags=subprocess.CREATE_NO_WINDOW, env=dict(env, SDK_EXPECTED=json.dumps(expected)),
    )
    (project / f"{stage}.log").write_text(result.stdout + result.stderr, encoding="utf-8")
    if result.returncode or not all(
        any((project / "saves").glob(f"{stage}-{n}-*.save")) for n in range(len(routes))
    ):
        raise RuntimeError(f"See {project / (stage + '.log')}")
    print(name, stage, *[line for line in result.stdout.splitlines()
                         if "Test cases :" in line or "Assertions :" in line], flush=True)
    test.unlink()
    test.with_suffix(".rpyc").unlink(missing_ok=True)


def verify(sdk, cli, project, dictionary):
    env = SDK["environment"](project / "profile")
    execute = SDK["command"]
    original = execute(cli, env, project, "scan")
    pairs = {entry["source"]: entry["source"] for entry in original["entries"]}
    translated = (json.loads(dictionary.read_text(encoding="utf-8-sig")) if dictionary
                  else PROBES[project.name])
    if not translated or any(s not in pairs for s in translated):
        raise ValueError("This dictionary contains unknown keys or is empty")
    pairs.update(translated)
    changed = sum(s != t for s, t in pairs.items())
    if not changed:
        raise ValueError("No translated text")
    print(f"{project.name}: {changed}/{len(pairs)} changed", flush=True)
    path = project / "dictionary.json"
    path.write_text(json.dumps(pairs, ensure_ascii=False), encoding="utf-8")
    play(sdk, project, env, "original", {})
    status = execute(cli, env, project, "translate", "--dictionary", path)
    if status["count"] != len(pairs):
        raise AssertionError("Unexpected patch size")
    play(sdk, project, env, "translated", pairs)
    execute(cli, env, project, "uninstall")
    if execute(cli, env, project, "scan")["installed"]:
        raise AssertionError("Uninstall failed")
    play(sdk, project, env, "restored", {})


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sdk", type=Path, default=ROOT / ".tools/renpy-8.6.2-sdk")
    parser.add_argument("--cli", type=Path, default=ROOT / "target/release/droplingo.exe")
    parser.add_argument("--ace", type=Path, default=ACE)
    parser.add_argument("--prepare-only", action="store_true")
    parser.add_argument("--game", choices=["ace", "question"])
    parser.add_argument("--dictionary", type=Path)
    args = parser.parse_args()
    sdk = args.sdk.resolve(strict=True)
    target = PROJECTS if args.prepare_only else Path(tempfile.mkdtemp(
        prefix="v041-play-", dir=ROOT / "target")) / "projects"
    if args.dictionary and (not args.game or args.prepare_only):
        parser.error("--dictionary requires one --game and a playback run")
    prepare(target, sdk, args.ace, args.game)
    print(target, flush=True)
    if not args.prepare_only:
        for name in ([args.game] if args.game else ["ace", "question"]):
            verify(sdk, args.cli.resolve(strict=True), target / name, args.dictionary)


if __name__ == "__main__":
    main()
