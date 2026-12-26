"""V0.8.4 quality-mode study. Offline unless --live is explicitly selected."""
import argparse
from collections import Counter
from contextlib import contextmanager
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import re
import secrets
import sqlite3
import subprocess
import threading

import forecast_study as forecast


ROOT = Path(__file__).resolve().parents[1]
SMALL = "ace31fef331de33a662a85f2c05dc32a1f51ea7c31c054af442bcc194c7c81f9"
SCAN = "04671704ae8dfd4df919e2dc27e0cd84d4d190f01599e5cd3cb96b2f81b6553a"


QUOTA = {"choice":8, "interface":10, "narration":12, "dense":23, "variable":17, "long":10, "ordinary":20}


def category(chunk):
    if all(r["kind"] == "interface" for r in chunk):
        return "interface"
    if any(r["kind"] == "choice" for r in chunk):
        return "choice"
    texts = [r["source"] for r in chunk]
    if any(re.search(r"[\[\t\n%\\]", s) for s in texts):
        return "variable"
    if any(len(s) > 140 for s in texts):
        return "long"
    if sum(s.count("{") for s in texts) >= 20:
        return "dense"
    if any(r["kind"] == "narration" for r in chunk):
        return "narration"
    return "ordinary"


def large_windows(rows):
    # Disjoint, contiguous windows. Exclude every key from the 320 pilot,
    # including duplicates at other positions and unrelated character definitions.
    seen = {r["source"] for r in forecast.select(rows, 320)[1]}
    bins = {}
    for i in range(0, len(rows)-19, 20):
        chunk = rows[i:i+20]
        if len({r["file"] for r in chunk}) > 1 or len({r["kind"] == "interface" for r in chunk}) > 1:
            continue
        if any(r["kind"] == "character" or len(r["source"]) > 360 or r["source"] in seen for r in chunk):
            continue
        if len({r["source"] for r in chunk}) < 17:
            continue
        bins.setdefault(category(chunk), []).append(i)
    selected = []
    for key, n in QUOTA.items():
        group = bins[key]
        if len(group) < n:
            raise ValueError("insufficient eligible windows")
        for j in range(n):
            start = group[(2*j+1)*len(group)//(2*n)]
            selected.append((start, start+20))
    return sorted(selected)


def select(rows, group):
    if group == "large":
        return forecast.render(rows, large_windows(rows))
    return forecast.select(rows, 320)


def check(rows):
    plain, original = select(rows, "plain")
    protected, again = select(rows, "protected")
    assert plain == protected and original == again
    assert hashlib.sha256(plain.encode()).hexdigest() == SMALL
    assert len(original) == 320 and len({r["source"] for r in original}) == 294
    windows = large_windows(rows)
    script, sample = select(rows, "large")
    assert len(sample) == 2000 and len(windows) == 100
    assert len({r["source"] for r in sample}) == 1893
    assert not {r["source"] for r in original}.intersection(r["source"] for r in sample)
    assert Counter(category(rows[a:b]) for a,b in windows) == QUOTA
    assert all(len({r["file"] for r in rows[a:b]}) == 1 for a,b in windows)
    assert all(r["speaker"] is None or re.fullmatch(r"[a-zA-Z_]\w*",r["speaker"]) for r in sample)
    assert Counter(r["kind"] for r in sample) == {"dialogue":1675, "narration":97, "choice":28, "interface":200}
    print("sample counts", Counter(r["kind"] for r in sample))
    assert hashlib.sha256(script.encode()).hexdigest() == "6c3a361de570db8d6e03abcc8e2180b6d3cf7610effaea819625dcb633ae81ad"
    assert caps("large") == (750000, 500)
    assert caps("plain") == caps("protected") == (150000, 90)
    with mock("protected", inject=True) as (port, stats):
        assert port > 0 and not stats
    print("sample digest", hashlib.sha256(script.encode()).hexdigest())


def caps(group):
    return (750000, 500) if group == "large" else (150000, 90)


@contextmanager
def mock(group, inject=False):
    stats = Counter()
    lock = threading.Lock()

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_POST(self):
            req = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            wire = req["messages"][1]["content"]
            payload = json.loads(wire)
            task = payload["task"]
            repair = "本次为补译" in req["messages"][0]["content"]
            if task not in ("translate", "review"):
                self.send_error(403)
                return
            items = payload["items"]
            answers = []
            with lock:
                stats[task] += 1
                if repair:
                    stats["repair"] += 1
                    assert len(items) == 1
                for item in items:
                    text = item["source"]
                    masked = "⟦" in text
                    if masked:
                        assert group != "plain" or repair
                        stats["masked"] += 1
                    if not repair and task == "translate":
                        stats["initial_rows"] += 1
                        if inject and not stats["fault"] and (masked or "{" in text):
                            text = "模拟丢失控制符"
                            stats["fault"] += 1
                    answers.append({"id": item["id"], "text":"译" + text})
            inp = 630 + len(wire) // 3
            out = 7 * len(items) + sum(len(x["source"]) for x in items) // 4
            msg = json.dumps({
                "choices": [{"message":{"content":json.dumps({"translations":answers})},
                             "finish_reason":"stop"}],
                "usage":{"prompt_tokens":inp,"completion_tokens":out,"total_tokens":inp+out,
                         "prompt_tokens_details":{"cached_tokens":384}}
            }).encode()
            self.send_response(200)
            self.send_header("Content-Length", str(len(msg)))
            self.end_headers()
            self.wfile.write(msg)

    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as srv:
        thread = threading.Thread(target=srv.serve_forever, daemon=True)
        thread.start()
        try:
            yield srv.server_port, stats
        finally:
            srv.shutdown()
            thread.join()


def local_answers(group):
    folder = ROOT / "target" / ("v084-live-" + group)
    report = json.loads((folder / "result.json").read_bytes())
    if report["group"] != group or report["unique"] != 294:
        raise ValueError("expected completed 320 comparison")
    (path,) = (folder / "workspaces").glob("*.sqlite3")
    db = sqlite3.connect(path.as_uri() + "?mode=ro", uri=True)
    try:
        result = db.execute("SELECT id,source,target FROM entries WHERE mode='quality' ORDER BY id").fetchall()
        if len(result) != report["unique"]:
            raise ValueError("incomplete language sample")
        return result
    finally:
        db.close()


def compare():
    # Only local row numbers, original lines and alternate translations. No
    # speaker metadata, game paths, request payloads or remote evaluation.
    changes = []
    for a, b in zip(local_answers("plain"), local_answers("protected"), strict=True):
        if a[:2] != b[:2]:
            raise ValueError("sample IDs do not line up")
        if a[2] != b[2]:
            changes.append({"id": a[0], "source":a[1], "plain":a[2], "protected":b[2]})
    target = ROOT / "target/v084-comparison.json"
    target.write_text(json.dumps(changes, ensure_ascii=False, indent=2), encoding="utf-8")
    print("different translations", len(changes), "of 294, local review in target/v084-comparison.json")


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--group", choices=["plain","protected","large"], default="protected")
    modes = cli.add_mutually_exclusive_group()
    modes.add_argument("--live", action="store_true", help="requires separate model, corpus and budget approval")
    modes.add_argument("--self-test", action="store_true")
    modes.add_argument("--compare", action="store_true", help="local comparison of completed small groups")
    modes.add_argument("--inject", action="store_true", help="drop a control in one local mock reply")
    cli.add_argument("--resume", action="store_true", help="use only under the original unchanged authorization")
    cli.add_argument("--tokens", type=int)
    cli.add_argument("--requests", type=int)
    cli.add_argument("--model")
    args = cli.parse_args()
    if args.live and (args.model != "deepseek-v4.1-flash-1214" or not args.tokens or not args.requests):
        cli.error("supply the approved model, tokens and requests")
    if not args.live and (args.resume or args.model):
        cli.error("offline mode does not accept --resume or --model")
    if args.compare:
        return compare()
    raw = (ROOT / "target/v082-trial/scan.json").read_bytes()
    if hashlib.sha256(raw).hexdigest() != SCAN:
        cli.error("expected the original V0.8.2 offline scan")
    rows = json.loads(raw)["entries"]
    if args.self_test:
        return check(rows)
    script, sample = select(rows, args.group)
    t, n = caps(args.group)
    tokens = args.tokens if args.tokens is not None else t
    requests = args.requests if args.requests is not None else n
    if not 0 < tokens <= t or not 0 < requests <= n:
        cli.error("invalid study cap")
    job = {"model":args.model or "loopback", "script":script, "group":args.group,
           "tokens":tokens, "requests":requests, "resume":args.resume}
    exe = ROOT / "target/release/examples/repair_study.exe"
    if not exe.is_file():
        cli.error("first run cargo build --locked --offline --release -p droplingo-desktop --example repair_study")

    def execute(mode):
        proc = subprocess.run([exe, mode], cwd=ROOT, input=json.dumps(job).encode())
        if proc.returncode:
            raise SystemExit(proc.returncode)

    if args.live:
        execute("live")
    else:
        with mock(args.group, args.inject) as (port, stats):
            job.update(port=port, mock_id=secrets.randbits(63))
            execute("mock")
        assert stats["initial_rows"] == len({r["source"] for r in sample})
        if args.group != "plain":
            assert stats["masked"] > 0
        if args.inject:
            assert stats["fault"] == stats["repair"] == 1
        print("mock", dict(stats))


if __name__ == "__main__":
    main()
