"""Scan the two original continuity stories offline and optionally audit a saved run.

    python scripts/test-continuity.py --cli target/release/droplingo.exe
    python scripts/test-continuity.py --dictionary-dir target/continuity-results

The optional directory contains en.json and ja.json as source -> translation
objects exported by prompt_lab. Fixtures and expected facts are kept separate.
Lexical matches are review signals, not judgments on translation quality.
"""
import argparse
import json
from pathlib import Path
import re
import subprocess

ROOT = Path(__file__).resolve().parents[1]
STORIES = ROOT / "tests/continuity"

# Unique source fragments paired with necessary (not sufficient) clues.
CHECKS = {
    "en": [
        ("Ada is my older sister.", r"姐"),
        ("a postman, not a pilot", r"邮|送信", r"不|没|并非|而非"),
        ("If you hear 3 short blasts", r"3", r"不|别|禁|切勿|千万.{0,3}别"),
        ("They left a message.", r"留言|留.{0,4}[话信消息字]"),
        ("Our mother was Lark.", r"妈|母亲"),
        ("The beacon stayed dark.", r"暗|黑|没|未|不"),
        ("my big sister again", r"姐"),
    ],
    "ja": [
        ("弟の律", r"弟"),
        ("父は監督じゃない", r"不|并非|没", r"导演"),
        ("赤いランプが消えるまで", r"红", r"不|别|勿|等"),
        ("切符を2枚", r"2", r"票"),
        ("あの映写技師は、母だった", r"妈|母亲", r"放映"),
        ("姉ちゃん、おかえり", r"姐", r"回"),
        ("父の声じゃなかった", r"不|没|并非"),
    ],
}
# Each route has an exclusive recurring detail. The subsequent text is shared.
BRANCHES = {
    "en": (("Take the stairs", "red ribbon", "红.{0,3}[带绸缎]"),
           ("Take the tunnel", "brass seal", "黄?铜.{0,3}[章印]")),
    "ja": (("屋上へ行く", "青い傘", "[蓝青].{0,3}伞"),
           ("地下へ行く", "白い手袋", "白.{0,3}手套")),
}
NAMES = {"en": ("Ada", "Kit"), "ja": ("澪", "律")}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def scan(cli, lang):
    project = STORIES / lang
    require((project / "game/script.rpy").is_file(), f"missing {lang} story")
    result = subprocess.run([cli, "scan", project], text=True, encoding="utf-8",
                            capture_output=True, check=True)
    game = json.loads(result.stdout)
    rows = game["entries"]
    require(not game["warnings"] and not game["installed"], "unexpected warning or patch")
    src = [r["source"] for r in rows]
    require(80 <= game["count"] == len(rows) == len(set(src)) <= 110, "expected 80–110 unique rows")
    require({r["source"] for r in rows if r["kind"] == "character"} >= set(NAMES[lang]),
            "missing named speakers")
    require(all(sum(name in s for s in src) >= 4 for name in NAMES[lang]), "missing name callbacks")
    require(any("{i}" in s and "{/i}" in s for s in src) and any("[guest]" in s for s in src),
            "missing control coverage")
    anchors = []
    for fragment, *_ in CHECKS[lang]:
        hits = [i for i, s in enumerate(src) if fragment in s]
        require(len(hits) == 1, f"missing or repeated anchor {fragment}")
        anchors.append(hits[0])
    require(anchors[0] < 12 and anchors[-1] - anchors[0] >= 65, "callbacks too close")
    route = [r["source"] for r in rows if r["kind"] == "choice"]
    require(route == [b[0] for b in BRANCHES[lang]], "choice order changed")
    script = (project / "game/script.rpy").read_text(encoding="utf-8")
    require(re.findall(r"^label (\w+):", script, re.M) == ["start", "scene2", "scene3", "scene4"],
            "expected four scenes")
    require(re.findall(r"^    jump (\w+)$", script, re.M) == ["scene2", "scene3", "scene4"],
            "expected three direct links")
    ids = [src.index(c) for c in route]
    ids.append(next(i for i, r in enumerate(rows) if i > ids[1] and
                    not script.splitlines()[r["line"] - 1].startswith("        ")))
    require(ids[-1] < min(anchors[-2:]), "ending must follow branch join")
    for j, (_, cue, _) in enumerate(BRANCHES[lang]):
        indices = [i for i, s in enumerate(src) if cue in s]
        require(len(indices) >= 2 and all(ids[j] < i < ids[j+1] for i in indices),
                f"route cue {cue} should recur only inside its branch")
    print(f"PASS {lang} • {len(rows)} unique lines • 4 scenes • 2 branches • "
          f"{anchors[-1] - anchors[0]} rows from setup to callback")
    return rows


def audit(rows, lang, file):
    d = json.loads(file.read_text(encoding="utf-8-sig"))
    require(isinstance(d, dict) and set(d) == {r["source"] for r in rows},
            f"{file} does not match this story")
    hits = {"facts": [], "names": [], "route terms": [], "route isolation": []}

    def record(check, ok, line):
        hits[check].append(bool(ok))
        if not ok:
            print(f"  review {lang} script.rpy L{line} • {check}")

    for row in rows:
        s, line = row["source"], row["line"]
        t = d[s]
        require(isinstance(t, str) and t.strip(), f"invalid translation L{line}")
        controls = r"\[guest\]|\{/?i\}|\d+"
        require(re.findall(controls, s) == re.findall(controls, t), f"altered controls L{line}")
        for fragment, *patterns in CHECKS[lang]:
            if fragment in s:
                record("facts", all(re.search(p, t) for p in patterns), line)
        for name in NAMES[lang]:
            if name != s and name in s:
                record("names", d[name] in t, line)
        for _, cue, pattern in BRANCHES[lang]:
            if cue in s:
                record("route terms", re.search(pattern, t), line)
            else:
                record("route isolation", not re.search(pattern, t), line)
    print("Lexical checks only • omitted names and alternate wording need review")
    for check, flags in hits.items():
        print(f"  {check} {sum(flags)}/{len(flags)}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, default=ROOT / "target/release/droplingo.exe")
    parser.add_argument("--dictionary-dir", type=Path)
    args = parser.parse_args()
    for language in CHECKS:
        entries = scan(args.cli.resolve(strict=True), language)
        if args.dictionary_dir:
            audit(entries, language, args.dictionary_dir / f"{language}.json")
