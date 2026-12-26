"""Offline by default. The optional live mode requires separate approval."""
import argparse
from collections import Counter
from contextlib import contextmanager
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import secrets
import subprocess
import threading
import time

ROOT = Path(__file__).resolve().parents[1]


# Fixed, previously scanned excerpts. No generated prose or unrelated scenes.
WINDOWS = [(145,159),(43347,43359),(43169,43195),(43063,43077),(34826,34840),
           (43040,43063),(43200,43220),(43280,43305),(42940,42952),
           (43481,43505),(43362,43410),(43424,43464),(43770,43790),(43149,43169),(43796,43804)]


def select(rows, count):
    return render(rows, WINDOWS[:{80: 5, 160: 9, 320: 15}[count]])


def render(rows, windows):
    lines, selected = [], []
    for i, (start, end) in enumerate(windows):
        chunk = rows[start:end]
        selected.extend(chunk)
        ui = chunk[0]["kind"] == "interface"
        lines.append(("screen part%d():" if ui else "label part%d:") % i)
        menu = False
        for row in chunk:
            value = json.dumps(row["source"], ensure_ascii=False)
            if row["kind"] == "choice":
                if not menu:
                    lines.append("    menu:")
                menu = True
                lines.extend(["        " + value + ":", "            pass"])
            else:
                menu = False
                who = "text" if ui else row["speaker"]
                lines.append("    " + (who + " " if who else "") + value)
        if not ui:
            lines.append("    return")
        lines.append("")
    return "\n".join(lines), selected


def check(rows):
    for count in (80, 160, 320):
        script, sample = select(rows, count)
        assert len(sample) == count and len(set(r["source"] for r in sample)) >= count * .8
        assert {r["kind"] for r in sample} == {"dialogue", "choice", "interface", "narration"}
        assert any(len(r["source"]) > 140 for r in sample)
        assert any(len(r["source"]) < 10 for r in sample)
        assert any("{" in r["source"] for r in sample)
        print(count, Counter(r["kind"] for r in sample), hashlib.sha256(script.encode()).hexdigest())


@contextmanager
def mock(sample):
    allowed = {row["source"] for row in sample}
    seen = Counter()

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_POST(self):
            req = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
            payload = json.loads(req['messages'][1]['content'])
            items = payload['items']
            task = payload['task']
            if task not in ("translate", "review") or not all(x['source'] in allowed for x in items):
                self.send_error(403)
                return
            if task == "translate":
                seen.update(x['source'] for x in items)
            translations = [{"id": i["id"], "text": "译" + i["source"]} for i in items]
            size = sum(len(x['source']) for x in items)
            inp = 630 + len(req["messages"][1]["content"]) // 3
            out = 7 * len(items) + size // 4
            time.sleep(.09 + out * .002)
            msg = json.dumps({
                "choices":[{"message":{"content":json.dumps({"translations": translations})},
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
            yield srv.server_port
        finally:
            srv.shutdown()
            thread.join()
    assert set(seen) == allowed and all(n == 1 for n in seen.values()), "duplicate or missing initial translations"


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--sample", type=int, choices=[80,160,320], default=160)
    cli.add_argument("--batches", type=int, default=3)
    cli.add_argument("--sample-tokens", type=int, default=40000)
    cli.add_argument("--sample-requests", type=int, default=8)
    cli.add_argument("--live", action="store_true", help="requires separate authorization")
    cli.add_argument("--resume", action="store_true", help="same authorization and workspace only")
    cli.add_argument("--tokens", type=int)
    cli.add_argument("--requests", type=int)
    cli.add_argument("--model")
    cli.add_argument("--self-test", action="store_true")
    args = cli.parse_args()
    if args.live and (args.model != "deepseek-v4.1-flash-1214" or not args.tokens or not args.requests):
        cli.error("signed-off model, tokens and requests are mandatory")
    if not args.live and (args.resume or args.model):
        cli.error("mock mode accepts neither --resume nor --model")
    raw = (ROOT/"target/v082-trial/scan.json").read_bytes()
    if hashlib.sha256(raw).hexdigest() != "04671704ae8dfd4df919e2dc27e0cd84d4d190f01599e5cd3cb96b2f81b6553a":
        cli.error("expected the reviewed offline scan")
    rows = json.loads(raw)["entries"]
    if args.self_test:
        return check(rows)

    script, sample = select(rows, args.sample)
    job = {"model":args.model or "loopback", "script":script, "sample":args.sample,
           "tokens":args.tokens if args.tokens is not None else 250000,
           "requests":args.requests if args.requests is not None else 110,
           "batches":args.batches,"sample_tokens":args.sample_tokens,
           "sample_requests":args.sample_requests,"resume":args.resume}
    exe = ROOT/"target/release/examples/forecast_study.exe"
    if not exe.is_file():
        cli.error("first run cargo build --locked --offline --release -p droplingo-desktop --example forecast_study")

    def execute(mode):
        proc = subprocess.run([exe,mode], cwd=ROOT, input=json.dumps(job).encode())
        if proc.returncode:
            raise SystemExit(proc.returncode)

    if args.live:
        execute("live")
    else:
        with mock(sample) as port:
            job.update(port=port, mock_id=secrets.randbits(63))
            execute("mock")


if __name__ == "__main__":
    main()
