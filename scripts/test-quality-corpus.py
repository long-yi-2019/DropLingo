"""Verify the development/holdout split through the product's offline scanner."""
import argparse
from collections import Counter
import json
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
SAMPLES = ROOT / "tests/quality"


def check(cli, language):
    game = SAMPLES / language
    process = subprocess.run(
        [cli, "scan", game], text=True, encoding="utf-8", capture_output=True, check=False,
    )
    assert process.returncode == 0, process.stderr
    scan = json.loads(process.stdout)
    entries = scan["entries"]
    assert not scan["warnings"] and not scan["installed"], "unexpected warning or installed patch"
    unique = len({row["source"] for row in entries})
    assert scan["count"] == len(entries) == unique == 100, f"{len(entries)} rows, {unique} distinct"
    lines = (game / "game/script.rpy").read_text(encoding="utf-8").splitlines()
    labels = [(i, m[1]) for i, line in enumerate(lines, 1)
              if (m := re.match(r"label (\w+):", line))]
    assert [label for _, label in labels] == (
        ["start"] + [f"dev_{n:02d}" for n in range(2, 9)] + ["holdout_09", "holdout_10"]
    ), "label order changed"
    for index, (start, label) in enumerate(labels):
        end = labels[index + 1][0] if index < 9 else len(lines) + 1
        group = entries[10 * index:10 * (index + 1)]
        assert all(start < row["line"] < end for row in group), label
        assert {row["speaker"] for row in group} >= {None, "mina", "kai"}, label
        body = [line.strip() for line in lines[start:end - 1]
                if line.strip() and not line.lstrip().startswith("#")]
        assert body[-1] == "return", f"{label} needs its own return"
    for name, split in (("development", entries[:80]), ("holdout", entries[80:])):
        kinds = Counter(row["kind"] for row in split)
        assert kinds["choice"] >= 2 and kinds["narration"] >= 2, f"{name}: missing branches"
        text = "\n".join(row["source"] for row in split)
        assert all(s in text for s in ("[guest]", "{i}", "{/i}")), f"{name}: missing controls"
        assert any("\n" in row["source"] for row in split), f"{name}: missing line break"
        assert re.search(r"[ぁ-ん]" if language == "ja" else r"[A-Za-z]+", text), name
    cues = ("先輩", "さん", "ません", "橋", "箸") if language == "ja" else (
        "didn't", "they", "sole", "soul", "kiddo",
    )
    for cue in cues:
        assert any(cue in row["source"] for row in entries[:80]), f"missing cue: {cue}"
    print(f"PASS {language}: 10 scenes, 100 unique entries (80 development, 20 holdout)")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, default=ROOT / "target/release/droplingo.exe")
    args = parser.parse_args()
    failed = False
    for lang in ("en", "ja"):
        try:
            check(args.cli.resolve(strict=True), lang)
        except AssertionError as exc:
            print(f"FAIL {lang}: {exc}", file=sys.stderr)
            failed = True
    sys.exit(int(failed))
