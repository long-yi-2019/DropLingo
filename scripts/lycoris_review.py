"""Offline, occurrence-aligned evaluation. Only questions.jsonl is judge input."""
import argparse
from itertools import combinations
import json
from pathlib import Path
from random import SystemRandom
from secrets import token_hex
from statistics import mean

ARMS = ("native", "old", "new")
PAIRS = tuple(combinations(ARMS, 2))
WEIGHTS = (40, 25, 20, 10, 5)
DIMS = ("准确", "自然", "上下文一致", "角色语气", "游戏表达")


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def number(i):
    return type(i) is int and i >= 0


def text(s):
    return isinstance(s, str) and s.strip()


def json_lines(path):
    with path.open(encoding="utf-8-sig") as file:
        return [json.loads(line) for line in file if line.strip()]


def spread(groups, count):
    """Sample across the whole story. Give rare narrator passages priority within strata."""
    require(len(groups) >= count, "没有足够的独立连续片段")
    for i in range(count):
        part = groups[i * len(groups) // count:(i + 1) * len(groups) // count]
        yield max(enumerate(part), key=lambda x: (
            sum(row["kind"] == "Narration" for row in x[1]), -abs(x[0] - len(part) // 2)))[1]


def select(rows):
    """Freeze samples from source only. Never select good/bad examples by their translation."""
    ids = set()
    for row in rows:
        require(isinstance(row, dict) and number(row["id"]) and row["id"] not in ids and
                isinstance(row["scene"], str) and number(row["branch"]) and
                row["kind"] in ("Dialogue", "Narration", "Interface", "Character", "Choice") and
                (row["speaker"] is None or isinstance(row["speaker"], str)) and
                text(row["source"]) and text(row["target"]), "重复或无效的语料位置")
        ids.add(row["id"])
    groups = {True: [], False: []}
    run, last = [], None
    for row in sorted(rows, key=lambda x: x["id"]):
        if row["kind"] == "Character":
            continue
        ui = row["kind"] in ("Interface", "Choice")
        context = (ui, row["scene"], row["branch"])
        if not run or last != context or row["id"] != run[-1]["id"] + 1:
            run = []
        last = context
        run.append(row)
        if len(run) == 10:
            groups[ui].append(run)
            run = []
    # Protect the longest stretch of narration for the holdout. A repeated
    # pause on either side of it should not eliminate both narrator scenes.
    story = groups[False]
    rare = [g for g in story if any(row["kind"] == "Narration" for row in g)]
    reserved = set()
    if len(rare) > 1:
        longest = max(rare, key=lambda g: sum(r["kind"] == "Narration" for r in g))
        offsets = [i for i, r in enumerate(longest) if r["kind"] == "Narration"]
        segment = longest[offsets[0]:offsets[-1] + 1]
        story[story.index(longest)] = segment
        reserved = {r["source"] for r in segment}
    available = [g for g in story if not any(r["source"] in reserved for r in g)]
    dev = [*spread(available, 9), *spread(groups[True], 1)]
    seen = {r["source"] for g in dev for r in g}
    clean = {ui: [g for g in gs if not any(r["source"] in seen for r in g)] for ui, gs in groups.items()}
    return {"dev": dev, "holdout": [*spread(clean[False], 18), *spread(clean[True], 2)]}


def question(group, order, old, new):
    dictionaries = dict(old=old, new=new)
    items = [dict(id=i, source=r["source"], speaker=r["speaker"], kind=r["kind"])
             for i, r in enumerate(group)]
    candidates = [dict(id=i, targets=[r["target"] if arm == "native" else dictionaries[arm][r["source"]]
                                      for r in group]) for i, arm in enumerate(order)]
    return dict(items=items, candidates=candidates)


def build(groups, old, new, rng):
    token = token_hex(16)
    comparisons, first, second = [], [], []
    for group in groups:
        for pair in PAIRS:
            order = list(pair)
            rng.shuffle(order)
            item = dict(order=order, rows=[r["id"] for r in group], questions=[])
            comparisons.append(item)
            q = question(group, order, old, new)
            if q["candidates"][0]["targets"] != q["candidates"][1]["targets"]:
                first.append((item, q))
                second.append((item, question(group, order[::-1], old, new)))
    rng.shuffle(first)
    rng.shuffle(second)
    questions = []
    for i, (item, q) in enumerate(first + second):
        item["questions"].append(i)
        questions.append(dict(reviewId=token, id=i, **q))
    return dict(reviewId=token, comparisons=comparisons), questions


def prepare(rows, old, new, out, *, rng=None, split="both"):
    samples = select(rows)
    for d in (old, new):
        require(isinstance(d, dict) and all(text(d.get(r["source"])) for r in rows), "译稿缺少原文或译文为空")
    out.mkdir(parents=True, exist_ok=False)
    for name, groups in samples.items():
        if split not in ("both", name):
            continue
        key, questions = build(groups, old, new, rng or SystemRandom())
        folder = out / name
        folder.mkdir()
        (folder / "key.json").write_text(json.dumps(key), encoding="utf8")
        with (folder / "questions.jsonl").open("x", encoding="utf8") as file:
            for q in questions:
                print(json.dumps(q, ensure_ascii=False), file=file)
        (folder / "review.html").write_text(render(questions), encoding="utf8")
        print(f"{name}  {len(groups)} 组  {len(questions)} 道匿名题")


def score(row, size):
    values = row["values"]
    require(isinstance(values, list) and len(values) == 5 and all(number(v) and v <= 10 for v in values)
            and text(row["reason"]), "请提供完整评分和简评")
    errors = row["severe"]
    require(isinstance(errors, list) and all(number(i) and i < size for i in errors) and
            len(set(errors)) == len(errors), "严重错误位置重复或越界")
    return sum(w * v for w, v in zip(WEIGHTS, values))


def report(key, scores):
    """One vote per scene and pair. Never count a reversed display as a new sample."""
    grades = {}
    for row in scores:
        i = row["id"]
        require(number(i) and i not in grades and row["reviewId"] == key["reviewId"], "重复题号或批次不符")
        answers = row["scores"]
        require(isinstance(answers, list) and len(answers) == 2 and
                all(number(a["id"]) for a in answers) and {a["id"] for a in answers} == {0, 1},
                "两个候选的评分必须齐全")
        grades[i] = sorted(answers, key=lambda a: a["id"])
    totals = {"-".join(p): dict(wins=0, ties=0, losses=0, identical=0, reversed=0, gaps=[]) for p in PAIRS}
    severe = {a: set() for a in ARMS}
    evaluated = {a: set() for a in ARMS}
    seen = set()
    for comp in key["comparisons"]:
        ids, order, rows = comp["questions"], comp["order"], comp["rows"]
        require(len(order) == 2 and len(set(order)) == 2 and set(order) <= set(ARMS) and
                len(ids) in (0, 2) and all(number(i) for i in ids) and 1 <= len(rows) <= 10 and
                all(number(i) for i in rows) and len(set(rows)) == len(rows), "损坏的匿名映射")
        pair = sorted(order, key=ARMS.index)
        name = "-".join(pair)
        require((name, tuple(rows)) not in seen, "重复的匿名映射")
        seen.add((name, tuple(rows)))
        result = totals[name]
        if not ids:
            result["identical"] += 1
        gaps = []
        for i, sequence in zip(ids, (order, order[::-1])):
            require(i in grades, "缺少正向或反向评分")
            points = {}
            for arm, answer in zip(sequence, grades.pop(i)):
                points[arm] = score(answer, len(rows))
                severe[arm].update(rows[n] for n in answer["severe"])
                evaluated[arm].update(rows)
            gaps.append(points[pair[0]] - points[pair[1]])
        gap = sum(gaps) / 200
        result["gaps"].append(gap)
        result["wins" if gap > 0 else "losses" if gap < 0 else "ties"] += 1
        result["reversed"] += int(bool(gaps) and gaps[0] * gaps[1] < 0)
    require(not grades and seen and len(seen) == 3 * len({rows for _, rows in seen}), "评分与题目数量不一致")
    for result in totals.values():
        result["meanGap"] = round(mean(result.pop("gaps")), 4)
    return dict(pairs=totals, evaluated={a: len(v) for a, v in evaluated.items()},
                severe={a: len(v) for a, v in severe.items()})


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    commands = cli.add_subparsers(required=True, dest="action")
    p = commands.add_parser("prepare")
    for field in ("pairs", "old", "new", "out"):
        p.add_argument("--" + field, type=Path, required=True)
    p.add_argument("--split", choices=["both", "dev", "holdout"], default="both")
    p = commands.add_parser("report")
    p.add_argument("--key", type=Path, required=True)
    p.add_argument("--scores", type=Path, required=True)
    p.add_argument("--out", type=Path)
    args = cli.parse_args()
    try:
        if args.action == "prepare":
            prepare(*(json.loads(p.read_bytes()) for p in (args.pairs, args.old, args.new)),
                    args.out, split=args.split)
        else:
            summary = report(json.loads(args.key.read_bytes()), json_lines(args.scores))
            output = json.dumps(summary, indent=2)
            if args.out:
                with args.out.open("x", encoding="utf8") as file:
                    print(output, file=file)
            print(output)
    except (KeyError, ValueError, TypeError, IndexError, OSError) as exc:
        cli.error(f"校验失败（{type(exc).__name__}），请检查输入文件、匿名批次与输出目录")

def render(questions):
    # Templates contain no answer key. Keep untrusted strings out of HTML and JS syntax.
    data = json.dumps(dict(questions=questions, dims=DIMS, weights=WEIGHTS), ensure_ascii=True)
    return PAGE.replace("@@DATA@@", data.replace("<", "\\u003c"))


PAGE = r'''<!doctype html><html lang="zh-CN"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">
<title>DropLingo · 译文盲评</title>
<style>
*{box-sizing:border-box}body{margin:0;color:#1c2944;background:#f3f6fc;font:15px/1.55 "Segoe UI","Microsoft YaHei",sans-serif}
main{margin:auto;max-width:1140px;padding:20px}header,nav,.bar{display:flex;align-items:center;flex-wrap:wrap;gap:10px}
h1,h2,p{margin:0}h1{font-size:21px}h2{font-size:16px}p,small{color:#53647b}strong{color:#2954bc}
section,.box{background:white;border:1px solid #d8e1ef;border-radius:12px;padding:16px;margin-top:14px}
nav{margin:14px 0}progress{accent-color:#2458d7;flex:1;min-width:90px}button,select,textarea{font:inherit;color:inherit;border:1px solid #cbd7e7;border-radius:8px;background:white;padding:7px 11px}
button{cursor:pointer}button:hover{border-color:#2458d7}button.primary{background:#2458d7;color:white}button:disabled{opacity:.5;cursor:auto}
.line,.heading{display:grid;grid-template-columns:1.15fr 1fr 1fr;gap:16px}
.heading{position:sticky;top:0;background:#eef3ff;padding:9px 12px;z-index:1}
.line{padding:13px 12px;border-bottom:1px solid #ebeff6}
.source{color:#435673}.cell{white-space:pre-wrap;overflow-wrap:anywhere;min-width:0}
label{display:block;font-size:13px;color:#52647f;margin-top:6px}label:has(:checked){color:#9b300f}input{accent-color:#bf4621}
.pair{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:14px}textarea{width:100%;display:block;margin:7px 0;resize:vertical}
.scale{display:flex;flex-wrap:wrap;gap:8px}.scale label{flex:1}.scale select{display:block;width:100%;min-width:58px}
#status{margin-top:10px;color:#2053bc}#status.error{color:#a33b10}
.mobile{display:none}[hidden]{display:none!important}details{margin-top:12px}summary{cursor:pointer;color:#315390}
@media(max-width:740px){main{padding:12px}.line,.pair{grid-template-columns:1fr;gap:7px}.line{padding:12px 0}
.heading{display:none}.mobile{display:inline-block;margin-right:8px}section,.box{padding:12px}.pair{gap:0}nav{gap:6px}h1{font-size:18px}button{padding:6px 9px}}
</style></head><body><main>
<header><h1>DropLingo · 译文盲评</h1><span id="count"></span><progress id="progress"></progress></header>
<p>按原文和说话人独立评价两份译文。可以平局。勾选会改变事件、人物关系或玩家判断的严重错误。</p>
<details><summary>评分说明与隐私</summary>
<p>每项 0–10 分。10 分无明显问题，7 分有小瑕疵，4 分影响理解，0 分缺失或严重错误。请给出具体理由。候选顺序已随机打乱，部分题会交换位置复评。</p>
<p>本页完全离线。分数仅暂存在当前页面，关闭前请导出。评分包含你的评语，注意妥善保管。</p></details>
<nav><button id="prev">上一题</button><select id="jump" aria-label="跳到题目"></select><button id="next">下一题</button>
<button id="resume">导入进度</button><button id="export">导出评分</button><button id="reveal" disabled>载入答案揭晓</button></nav>
<input hidden type="file" id="file" accept=".json,.jsonl,.txt">
<div id="status" role="status"></div>
<section id="save" hidden><h2>评分文件</h2>
<p>复制下列内容，按 UTF-8 保存为 scores.jsonl。尚未完成时也可暂存进度。</p>
<textarea id="result" readonly rows="4" aria-label="评分内容"></textarea>
<button id="write" hidden>选择保存位置</button> <button id="hide">收起</button></section>
<section id="reading"><div class="heading"><strong>原文</strong><strong id="a">译文 A</strong><strong id="b">译文 B</strong></div><div id="lines"></div></section>
<div id="ratings" class="pair"></div>
<nav><button class="primary" id="advance">完成本题，继续评分</button><small>每份译文请填写五项分数和简评。</small></nav>
<script id="data" type="application/json">@@DATA@@</script><script>
'use strict';
const $=id=>document.getElementById(id),{questions,dims,weights}=JSON.parse($('data').textContent);
const make=(type,parent,text='',css='')=>{const n=document.createElement(type);n.className=css;n.textContent=text;parent.append(n);return n};
const fresh=q=>({reviewId:q.reviewId,id:q.id,scores:[0,1].map(id=>({id,values:Array(5).fill(null),reason:'',severe:[]}))});
let index=0,answers=questions.map(fresh),mapping=null,opening=false;
const valid=a=>a.values.length===5&&a.values.every(v=>Number.isInteger(v)&&v>=0&&v<=10)&&a.reason.trim().length>0;
const complete=a=>a.scores.every(valid);
const note=(s,err=false)=>{$('status').textContent=s;$('status').className=err?'error':''};
const title=i=>mapping?mapping[index][i]:'译文 '+('AB'[i]);
function progress(){
 const n=answers.filter(complete).length;
 $('progress').max=questions.length||1;$('progress').value=n;
 $('count').textContent='已评 '+n+' / '+questions.length;
 $('reveal').disabled=!questions.length||n!==questions.length||!!mapping;
 $('jump').options[index].textContent='第 '+(index+1)+' 题'+(complete(answers[index])?' ✓':'');
 $('save').hidden=true;
}
function show(i){
 index=i;$('jump').value=String(i);$('lines').replaceChildren();$('ratings').replaceChildren();
 $('prev').disabled=i===0;$('next').disabled=i+1===questions.length;
 const q=questions[i], grades=answers[i].scores;
 $('a').textContent=title(0);$('b').textContent=title(1);
 q.items.forEach((item,row)=>{
  const line=make('div',$('lines'),'','line'),src=make('div',line,'','cell source');
  make('strong',src,(row+1)+' '+(item.speaker||'')+'  ');src.append(item.source);
  grades.forEach((g,j)=>{
   const cell=make('div',line,'','cell');
   make('strong',cell,title(j),'mobile');cell.append(q.candidates[j].targets[row]);
   const label=make('label',cell),input=make('input',label);input.type='checkbox';input.checked=g.severe.includes(row);
   input.disabled=!!mapping;label.append(' 严重错误');
   input.onchange=()=>{g.severe=input.checked?[...g.severe,row]:g.severe.filter(k=>k!==row);progress()};
  });
 });
 grades.forEach((g,j)=>{
  const box=make('div',$('ratings'),'','box');make('h2',box,title(j));const scale=make('div',box,'','scale');
  dims.forEach((d,k)=>{
   const label=make('label',scale,d+' '+weights[k]+'%'),sel=make('select',label);
   make('option',sel,'—').value='';
   for(let v=10;v>=0;v--)make('option',sel,String(v)).value=String(v);
   sel.value=String(g.values[k]??'');sel.disabled=!!mapping;
   sel.onchange=()=>{g.values[k]=sel.value===''?null:Number(sel.value);progress()};
  });
  const area=make('textarea',make('label',box,'简评'));area.rows=2;area.value=g.reason;area.disabled=!!mapping;
  area.oninput=()=>{g.reason=area.value;progress()};
 });
 $('advance').disabled=!!mapping;$('resume').disabled=!!mapping;progress();
}
function navigate(i){note('');show(i);window.scrollTo(0,0)}
$('prev').onclick=()=>navigate(index-1);$('next').onclick=()=>navigate(index+1);
$('jump').onchange=e=>navigate(Number(e.target.value));
$('advance').onclick=()=>{
 if(!complete(answers[index]))return note('请核对分数与简评。',true);
 const next=answers.findIndex((a,i)=>i>index&&!complete(a)),left=answers.findIndex(a=>!complete(a));
 if(left>=0)navigate(next>=0?next:left);else $('export').click();
};
$('export').onclick=()=>{
 $('result').value=answers.map(a=>JSON.stringify(a)).join('\n')+'\n';$('save').hidden=false;
 $('result').select();window.scrollTo(0,0);
 note(answers.every(complete)?'评分已完成。保存后可载入本轮 key.json 揭晓。':'尚未完成，导出后可用于恢复进度。');
};
$('hide').onclick=()=>{$('save').hidden=true};
$('write').hidden=!window.showSaveFilePicker;$('write').onclick=async()=>{
 try{const f=await window.showSaveFilePicker({suggestedName:'scores.jsonl'}),writer=await f.createWritable();
 await writer.write($('result').value);await writer.close();note('已保存。')}
 catch{note('未保存。也可复制评分内容。',true)}
};
$('resume').onclick=()=>{opening=false;$('file').click()};
$('reveal').onclick=()=>{opening=true;$('file').click()};
$('file').onchange=async()=>{
 try{
  const data=(await $('file').files[0].text()).trim(),token=questions[0].reviewId;
  if(opening){
   const key=JSON.parse(data),names={native:'游戏原有中文',old:'V0.9.0',new:'V0.9.1'},arr=[];
   if(key.reviewId!==token||!answers.every(complete))throw Error();
   for(const pair of key.comparisons){
    pair.questions.forEach((k,j)=>{if(arr[k])throw Error();arr[k]=(j?pair.order.slice().reverse():pair.order).map(v=>names[v])});
   }
   if(!questions.every((_,i)=>arr[i]?.length===2&&arr[i].every(v=>typeof v==='string')))throw Error();
   mapping=arr;show(0);note('已揭晓并锁定评分。可以切换题目查看来源。');
  }else{
   const rows=data.split('\n').map(s=>JSON.parse(s));
   if(rows.length!==questions.length||!rows.every((r,i)=>r.id===i&&r.reviewId===token&&r.scores.length===2&&
     r.scores.every((g,j)=>g.id===j&&Array.isArray(g.values)&&g.values.length===5&&
      g.values.every(v=>v===null||(Number.isInteger(v)&&v>=0&&v<=10))&&typeof g.reason==='string'&&
      Array.isArray(g.severe)&&g.severe.every(v=>Number.isInteger(v)&&v>=0&&v<questions[i].items.length)&&
      new Set(g.severe).size===g.severe.length)))throw Error();
   answers=rows;show(Math.max(0,answers.findIndex(a=>!complete(a))));note('已恢复本轮评分。');
  }
 }catch{note('文件与本轮题目不匹配，请检查后重试。',true)}
 finally{$('file').value=''}
};
questions.forEach((_,i)=>make('option',$('jump'),'第 '+(i+1)+' 题').value=String(i));
if(questions.length)show(0);else{document.querySelectorAll('nav,section,#ratings,progress').forEach(e=>e.hidden=true);note('本轮候选完全一致，已全部计平。')}
</script></main></body></html>'''


if __name__ == "__main__":
    main()
