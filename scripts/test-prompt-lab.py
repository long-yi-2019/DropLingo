"""Exercise the release lab against a loopback server only. No credentials."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from contextlib import closing
from os.path import commonprefix
import json
import sqlite3
import subprocess
from pathlib import Path
import tempfile
import threading
import sys

ROOT = Path(__file__).resolve().parents[1]
EXE = ROOT / "target/release/examples/prompt_lab.exe"
calls = []
payloads = []
wire_trace = []


class Handler(BaseHTTPRequestHandler):
    world = "测试背景"

    def log_message(self, *_):
        pass

    def do_POST(self):
        assert not self.headers.get('Authorization')
        data = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        assert data['model'] == 'loopback' and data['max_tokens'] == 4096
        content = json.loads(data['messages'][1]['content'])
        wire_trace.append(tuple(m["content"] for m in data["messages"]))
        payloads.append(data['messages'][1]['content'].encode("utf-8"))
        calls.append((data['messages'][0]['content'], content))
        if content['task'] == 'analyze':
            result = {"world": self.world, "terms": []}
        elif content['task'] == 'judge':
            assert not {'model','arm','version'} & set(content['scene'])
            result = {"scores":[{"id":c['id'],"values":[7,7,8,8,9],"reason":"模拟接口","severe":[]}
                                for c in content['scene']['candidates']]}
        else:
            # Identity keeps all placeholders intact. Never used as quality evidence.
            result = {"translations": [{"id": v["id"], "text": v["source"]} for v in content["items"]]}
        msg = json.dumps({"choices":[{"message":{"content":json.dumps(result)}}],
                          "usage":{"prompt_tokens":400,"completion_tokens":150,"total_tokens":550,
                                   "prompt_tokens_details":{"cached_tokens":256}}}).encode()
        self.send_response(200)
        self.send_header("Content-Length", str(len(msg)))
        self.end_headers()
        self.wfile.write(msg)


def measure_prefix(tmp, url, language):
    """Compare the wire format with an identical model, world and set of drafts."""
    game = tmp / language / "game"
    game.mkdir(parents=True)
    template = ("I left ticket {} at the station before the last train arrived."
                if language == "en" else "最終列車が来る前に、駅に切符を{}枚置きました。")
    lines = ['    "' + template.format(i) + '"' for i in range(1, 101)]
    (game / "script.rpy").write_text("\n".join(["label start:", *lines, "    return", ""]), encoding="utf8")
    captures = []
    for order in ("legacy", "current"):
        start = len(calls)
        name = language + order
        job = dict(game=str(game.parent), arm="D", batch=5, model="loopback", mock_url=url,
                   legacy_order=order == "legacy", ledger=str(tmp / (name + ".db")),
                   out=str(tmp / (name + ".jsonl")), limits=dict(tokens=10000000, calls=120))
        run = subprocess.run([EXE, "mock"], input=json.dumps(job).encode(), cwd=ROOT, capture_output=True)
        assert not run.returncode, run.stderr
        captures.append([(call, raw) for call, raw in zip(calls[start:], payloads[start:], strict=True)
                         if call[1]["task"] == "translate"])
    for (a, left), (b, right) in zip(*captures, strict=True):
        assert a == b and len(left) == len(right)
    return [[len(commonprefix([a[1], b[1]])) for a, b in zip(rows, rows[1:])] for rows in captures]


def exercise(tmp, url):
    ledger = tmp/'usage.db'
    def invoke(arm, out, **extra):
        job = dict(game="tests/quality/ja",count=10,model="loopback",arm=arm,
                   mock_url=url,out=str(tmp/out),ledger=str(ledger),limits={"tokens":100000,"calls":7})
        run = subprocess.run([EXE,'mock'],input=json.dumps({**job,**extra}).encode(),
                             cwd=ROOT,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
        return run.returncode,run.stderr.decode()
    for arm in 'ABCD':
        rc,error=invoke(arm,arm+'.jsonl')
        assert not rc,error
    assert len(calls)==6
    assert len(set(p for p,d in calls[:3]))==3
    assert calls[0][1]==calls[1][1]==calls[2][1]
    assert [d["task"] for p,d in calls[3:]]==['analyze','translate','review']
    assert calls[-1][1]["context"]["world"]=="测试背景"
    assert invoke('A','A.jsonl')[0]
    assert invoke('B','blocked.jsonl',limits={"tokens":100,"calls":7})[0]
    assert len(calls)==6
    question = {"id":0,"reviewId":"a"*32,"items":[{"id":0,"source":"Hello","speaker":None,"kind":"Dialogue"}],
                "candidates":[{"id":0,"targets":["嗨"]},{"id":1,"targets":["你好"]}]}
    f=tmp/'q.jsonl'
    f.write_text(json.dumps(question),encoding='utf-8')
    rc,error=invoke('judge','scores.jsonl',questions=str(f))
    assert not rc,error
    assert invoke('A','exhausted.jsonl')[0]
    assert len(calls)==7
    with closing(sqlite3.connect(ledger)) as db:
        assert db.execute('SELECT count(*),sum(input+output) FROM requests').fetchone()==(7,3850)
        assert db.execute("SELECT sum(cached) FROM requests").fetchone()==(7*256,)
    assert json.loads((tmp/'scores.jsonl').read_text(encoding='utf8'))['reviewId']==question['reviewId']
    rc, error = invoke("judge-091", "pairs.jsonl", questions=str(f), ledger=str(tmp/"pair.db"))
    assert not rc,error
    rubric = calls[-1][0]
    assert "恰好两项" in rubric and "不逐行评分" in rubric
    example = json.loads(rubric[rubric.index('{"scores":'):].rstrip("。"))
    assert [v["id"] for v in example["scores"]] == [0, 1]
    assert all(len(v["values"]) == 5 and v["severe"] == [] for v in example["scores"])
    rc, error = invoke('game','dictionary.json',game='tests/games/hello',count=None,
                       limits={"calls":60,"tokens":500000},ledger=str(tmp/'full.db'))
    assert not rc,error
    dictionary=json.loads((tmp/'dictionary.json').read_text(encoding='utf8'))
    assert len(dictionary)==10 and 'Alice' in dictionary
    assert not (ROOT / 'tests/games/hello/game/zz_droplingo.rpy').exists()
    begin=len(calls)
    rc,error=invoke('game-polish','polished.json',game='tests/games/hello',count=None,
                    limits={"calls":60,"tokens":500000},ledger=str(tmp/'quality.db'))
    assert not rc,error
    paid=calls[begin:]
    tasks=[d["task"] for _,d in paid]
    assert tasks[0]=='analyze' and 'review' in tasks and tasks[-1]=='polish',tasks
    assert all('issues' in d['context'] for _,d in paid if d['task']=='review')
    assert all('全文精校' in p for p,d in paid if d['task']=='polish')
    assert all(d['task']!='translate' for _,d in paid[tasks.index('polish'):])
    assert len(json.loads((tmp/'polished.json').read_text(encoding='utf8')))==10
    assert not (ROOT / 'tests/games/hello/game/zz_droplingo.rpy').exists()
    start = len(calls)
    profile = {"world":"两人正在游览银月学院。","terms":[]}
    rc,error=invoke('game-quality','fixed.json',game="tests/games/hello", count=None,
                    limits={"calls":60,"tokens":500000},ledger=str(tmp/'fixed.db'),fixed_profile=profile)
    assert not rc,error
    fixed = calls[start:]
    assert fixed and all(obj["task"] != "analyze" for _,obj in fixed)
    # The hello fixture has separate name and story batches. Only the
    # latter need the supplied world. No batch may invent an alternative.
    stories = [obj for _,obj in fixed if any(item.get("kind",obj["context"].get("kind")) not in ("Character","Interface") for item in obj["items"])]
    assert stories and len(stories)<len(fixed)
    for _,obj in fixed:
        if obj in stories:
            assert obj["context"]["world"] == profile["world"]
        else:
            assert not obj["context"].get("world")
    start = len(calls)
    rc,error=invoke('game-quality','control.json', game='tests/quality/en', count=None,
        limits={"calls":120,"tokens":1200000}, ledger=str(tmp/'control.db'),
        concurrency=2, legacy_order=True, warmup=False, memory=False)
    assert not rc,error
    assert all(list(d)==['context','items','task'] for _,d in calls[start:] if d['task']=='translate')
    assert all(list(d)==['context','task','items'] for _,d in paid if d['task']=='translate')
    assert len({p for p,d in paid if d["task"] in ("translate","review","polish")}) == 1
    Handler.world = "星海站是夜班列车终点，末班车抵达后检票口关闭。列车员负责将旅客的遗失物送至服务台，第二天再由站长逐一核对。"
    for language in ("en", "ja"):
        old, new = measure_prefix(tmp, url, language)
        assert len(old) == len(new) == 19 and sum(new) > sum(old)
        print(f"{language} 19 adjacent pairs: {sum(old)/19:.2f} -> {sum(new)/19:.2f} shared UTF-8 bytes")
    print("PASS A/B/C, D, judge, cap, persistent ledger, quality analysis, targeted review and polish")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(dir=ROOT/'target') as scratch, ThreadingHTTPServer(('127.0.0.1',0),Handler) as srv:
        threading.Thread(target=srv.serve_forever, daemon=True).start()
        try:
            exercise(Path(scratch),f'http://127.0.0.1:{srv.server_port}/v1')
        finally:
            srv.shutdown()
