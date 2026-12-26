"""Offline V0.9 regression on two disposable copies of the private Lycoris 1.0 fixture.

Requires the extracted game, V0.8.8 scan.json and reviewed screen-review.csv
under target/lycoris-v088. Only the DropLingo CLI runs, never the game.
"""
import argparse
from collections import Counter
import csv
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
BASE = ROOT / "target/lycoris-v088"
FIXTURE = BASE / "LycorisRadiata-1.0-pc"
CHINESE = FIXTURE / "game/tl/chinese"


def rows(scan):
    return Counter((e["file"], e["line"], e["kind"], e["speaker"], e["source"])
                   for e in scan["entries"])


def check_entries(scan, project):
    baseline = json.loads((BASE / "scan.json").read_bytes())
    with (BASE / "screen-review.csv").open(encoding="utf-8-sig", newline="") as f:
        reader = csv.reader(f)
        next(reader)
        rejected = Counter((file, int(line), kind, speaker, value)
                           for file, line, kind, speaker, value in reader)
    old, new = rows(baseline), rows(scan)
    bad_keys = {value for *_, value in rejected}
    assert old.total() == 1795 and len({value for *_, value in old}) == 1514
    assert rejected <= old and rejected.total() == 68 and len(bad_keys) == 41
    residual = sum(count for (*_, value), count in new.items() if value in bad_keys)
    assert residual == 0, f"Still translating {residual} screen configuration occurrences"
    # Another false positive was filtered *before* V0.8.8 emitted its entries:
    # style_prefix "skip" collided with the default table, unlike visible "Skip".
    protected = set(baseline["excluded"])
    table = (project / "game/tl/None/common.rpym").read_text(encoding="utf-8-sig")
    assert len(protected) == 12 and "skip" in protected
    assert all("old " + json.dumps(key) in table for key in protected)
    assert scan["excluded"] == sorted(protected - {"skip"})
    assert not protected.intersection(value for *_, value in new)
    expected = old - rejected
    assert expected == new, f"Lost {(expected - new).total()} old, added {(new - expected).total()} new"
    assert scan["occurrences"] == baseline["occurrences"] - 69
    assert scan["count"] == new.total() == 1727
    assert len({value for *_, value in new}) == 1473
    print(f"Removed 68 settings (41 keys), retained {expected.total()} occurrences, "
          "12 protected keys, 11 conflicts")


def snapshot(root):
    hashes = {}
    for path in root.rglob("*"):
        if path.is_file():
            digest = hashlib.sha256()
            with path.open("rb") as stream:
                for block in iter(lambda: stream.read(1024 * 1024), b""):
                    digest.update(block)
            hashes[path.relative_to(root)] = digest.digest()
    return hashes


def omit_scripts(path, names):
    if not Path(path).is_relative_to(CHINESE):
        return []
    return [name for name in names if Path(name).suffix.lower() in (".rpy", ".rpyc", ".rpym", ".rpymc")]


def check_copy(cli, folder, original):
    project = folder / "临时副本"
    shutil.copytree(FIXTURE, project, ignore=None if original else omit_scripts)
    assert (project / "game/tl/chinese/fonts/LXGWNeoXiHei.ttf").is_file()
    before = snapshot(project)
    env = {k: v for k, v in os.environ.items() if not k.startswith("DROPLINGO_")}

    def run(command, *options):
        result = subprocess.run([cli, command, project, *options], env=env, check=True,
                                stdout=subprocess.PIPE, timeout=90)
        return json.loads(result.stdout)

    scan = run("scan")
    assert not scan["installed"] and scan["compiled"] == (12 if original else 6)
    check_entries(scan, project)
    native = scan["nativeChinese"]
    print("Native:", native)
    assert native["hasSwitch"] and native["hasFont"]
    if original:
        assert native["status"] == "likely" and native["language"] == "chinese"
        assert native["storyTotal"] == native["storyMatched"] == 1590
        assert native["storyTranslated"] == 1454 and not native["limited"]
        assert (native["stringsMatched"], native["stringsTranslated"]) == (97, 84)
        assert (native["empty"], native["unchanged"]) == (0, 12)
    else:
        assert native["status"] == "none" and native["storyMatched"] == 0

    # Prefixing keeps interpolation markers, tags and numbers exactly as supplied.
    translations = {e["source"]: "试译" + e["source"] for e in scan["entries"]}
    dictionary = folder / "mock.json"
    dictionary.write_text(json.dumps(translations, ensure_ascii=False), encoding="utf-8")
    result = run("translate", "--dictionary", dictionary)
    assert result["count"] == len(translations)
    installed = run("scan")
    assert installed["installed"] and installed["nativeChinese"] == native
    assert installed["entries"] == scan["entries"] and installed["excluded"] == scan["excluded"]
    assert before.items() <= snapshot(project).items(), "Installing the patch changed original files"
    removal = run("uninstall")
    assert removal["removed"]
    assert before == snapshot(project), "SHA-256 or file set differs after uninstall"
    print(f"PASS {native['status']}: {len(translations)} mock translations, "
          f"{len(before)} files restored (SHA-256)")
    return scan["entries"]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, default=ROOT / "target/release/droplingo.exe")
    cli = parser.parse_args().cli.resolve(strict=True)
    if cli.name.lower() != "droplingo.exe" or cli.is_relative_to(FIXTURE):
        raise ValueError("Provide the DropLingo CLI executable")
    if not FIXTURE.is_dir():
        parser.error("Missing private fixture in target/lycoris-v088")
    with tempfile.TemporaryDirectory(dir=ROOT / "target", prefix="lycoris-") as tmp:
        complete = check_copy(cli, Path(tmp) / "完整", True)
        stripped = check_copy(cli, Path(tmp) / "保留字体", False)
        assert complete == stripped, "Native Chinese scripts affected English extraction"
