"""Counterbalanced whole-game comparison using one Rust ledger for both builds.
Defaults to a loopback responder. Profiles are explicit, approved terms/world only.
"""
import argparse
import hashlib
from contextlib import closing, contextmanager
import json
from os.path import commonprefix
from pathlib import Path
import runpy
import sqlite3
import subprocess
import threading
import time
from http.server import ThreadingHTTPServer

ROOT = Path(__file__).resolve().parents[1]
GAMES = {"en":"tests/quality/en", "ja":"tests/quality/ja",
         "story-en":"tests/continuity/en", "story-ja":"tests/continuity/ja",
         "ace":"target/v041-games/ace", "question":"target/v041-games/question"}


def paired(names):
    for turn in range(4):
        for i, name in enumerate(names):
            yield name, ("old","new")[i % 2 ^ int(turn in (1,2))], turn // 2 + 1


def profile(data):
    if (not isinstance(data, dict) or data.keys() != {"terms","world"} or
            not isinstance(data["terms"], list) or not isinstance(data["world"], str)):
        raise ValueError("Only terms and world are accepted")
    return data


def prefix_metrics(trace):
    """Only compare user content once the system messages match completely."""
    wire = [(s.encode(),u.encode()) for s,u in trace]
    shared = 0
    for (a,b),(c,d) in zip(wire,wire[1:]):
        shared += len(commonprefix((a,c)))
        if a == c:
            shared += len(commonprefix((b,d)))
    return dict(pairs=max(len(wire)-1,0),shared_bytes=shared,
                message_bytes=sum(len(a)+len(b) for a,b in wire),systems=len({s for s,_ in wire}))


def summary(rows):
    groups = {}
    for name, stages in (("body",("translate","review")),("total",None),
                         *((k,(k,)) for k in ("analyze","translate","review","polish"))):
        part = [r for r in rows if stages is None or r[0] in stages]
        if any(row[4] is None for row in part):
            raise ValueError("Unsettled call. Review the provider statement before continuing.")
        measured = [r for r in part if r[3] is not None and 0 <= r[3] <= r[1]]
        reported = sum(r[1] for r in measured)
        cached = sum(r[3] for r in measured)
        inputs = sum(r[1] for r in part)
        groups[name] = dict(calls=len(part), input=inputs, output=sum(r[2] for r in part),
                            cached=cached, miss=reported-cached, unknown_input=inputs-reported,
                            rate=round(100*cached/reported, 3) if reported else None,
                            request_ms=sum(r[4] for r in part))
    return groups


def read(d):
    path = d/"results.json"
    return json.loads(path.read_text("utf-8")) if path.exists() else []


def query(d, after):
    if not (d/"usage.db").exists():
        return []
    uri = (d/"usage.db").resolve().as_uri() + "?mode=ro"
    with closing(sqlite3.connect(uri, uri=True)) as db:
        return db.execute("SELECT task,input,output,cached,ms FROM requests WHERE id>? ORDER BY id",
                          (after,)).fetchall()


def record(d, name, start, elapsed, code, trace=None):
    log = read(d)
    if log and log[-1]["to"] != start:
        raise ValueError("Ledger changed outside this comparison")
    if log and log[-1]["exit"]:
        prev = log.pop()
        if prev["name"] != name:
            raise ValueError("Only the failed job may resume")
        start = prev["from"] - 1
        elapsed += prev["ms"]
    rows = query(d, start)
    item = {"name":name, "from":start+1, "to":start+len(rows),
            "ms":elapsed, "exit":code, **summary(rows)}
    if trace is not None:
        item["offline_prefix"] = prefix_metrics(trace)
    log.append(item)
    tmp = d/"results.tmp"
    tmp.write_text(json.dumps(log, indent=2), encoding="utf-8")
    tmp.replace(d/"results.json")
    return item


@contextmanager
def service(args):
    if args.live:
        if not args.host or not args.model:
            raise ValueError("Specify the approved service host and model")
        yield {"model":args.model,"host":args.host}, None
        return
    mock = runpy.run_path(str(ROOT/"scripts/test-prompt-lab.py"))
    handler = mock["Handler"]
    with ThreadingHTTPServer(("127.0.0.1",0), handler) as srv:
        threading.Thread(target=srv.serve_forever, daemon=True).start()
        try:
            yield {"model":"loopback","mock_url":f"http://127.0.0.1:{srv.server_port}/v1"}, mock["wire_trace"]
        finally:
            srv.shutdown()


def check_run(d, args, profiles):
    """Keep a single ledger scope when adding corpora or resuming a comparison."""
    config = {key:getattr(args,key) for key in ("live","model","host","tokens","calls")}
    path = d/"comparison.json"
    if path.exists():
        old = json.loads(path.read_text("utf-8"))
        if old["config"] != config:
            raise ValueError("Service, model and budget must stay fixed during the run")
        fingerprints = old["profiles"]
    elif (d/"usage.db").exists() or (d/"results.json").exists():
        raise ValueError("Unidentified ledger. Review existing charges before continuing.")
    else:
        fingerprints = {}
    for name, data in profiles.items():
        raw = json.dumps(data, sort_keys=True, separators=(",", ":")).encode()
        digest = hashlib.sha256(raw).hexdigest()
        if fingerprints.setdefault(name,digest) != digest:
            raise ValueError("Profile changed during the run")
    tmp = d/"comparison.tmp"
    tmp.write_text(json.dumps(dict(config=config,profiles=fingerprints),indent=2),encoding="utf-8")
    tmp.replace(path)


def run(args):
    d = args.out.resolve()
    d.mkdir(parents=True, exist_ok=True)
    if len(set(args.cases)) != len(args.cases):
        raise ValueError("Duplicate cases")
    profiles = {k:profile(json.loads((args.profiles/(k+".json")).read_text("utf-8"))) for k in args.cases}
    check_run(d, args, profiles)
    jobs = list(paired(args.cases))
    if args.first_pair:
        jobs = jobs[:2*len(args.cases)]
    with service(args) as (provider, trace):
        for game, build, turn in jobs:
            name = f"{game}-{build}-{turn}"
            path = d/(name+".json")
            log = read(d)
            if any(j["name"]==name and j["exit"]==0 for j in log):
                if not path.is_file():
                    raise ValueError("Missing completed dictionary")
                continue
            start = len(query(d, 0))
            if (log[-1]["to"] if log else 0) != start or (log and log[-1]["exit"] and log[-1]["name"]!=name):
                raise ValueError("Check ledger and incomplete jobs before running")
            job = dict(provider, arm="game-quality", game=GAMES[game], fixed_profile=profiles[game],
                       limits={"calls":args.calls, "tokens":args.tokens}, ledger=str(d/"usage.db"),
                       out=str(path), direct=True, max_output=4096, concurrency=2, warmup=True)
            if trace is not None:
                trace.clear()
            begin = time.monotonic()
            call = subprocess.run([getattr(args,build).resolve(),"live" if args.live else "mock"],
                                  input=json.dumps(job).encode(),cwd=ROOT)
            result = record(d,name,start,round((time.monotonic()-begin)*1000),call.returncode,trace)
            print(name,result["ms"],"ms",result["body"],flush=True)
            call.check_returncode()


if __name__=="__main__":
    cli=argparse.ArgumentParser(description=__doc__)
    for key in ("old","new","profiles","out"):
        cli.add_argument("--"+key,type=Path,required=True)
    cli.add_argument("--cases",nargs="+",choices=GAMES,required=True)
    cli.add_argument("--first-pair",action="store_true")
    cli.add_argument("--live",action="store_true")
    cli.add_argument("--model")
    cli.add_argument("--host")
    cli.add_argument("--tokens",type=int,required=True)
    cli.add_argument("--calls",type=int,required=True)
    run(cli.parse_args())
