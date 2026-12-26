"""Prepare anonymized prompt comparisons, then score them offline.

Only questions.jsonl belongs in a judge request. Keep key.json and the original
corpus local. Each line in scores-template.jsonl is one independent question.
"""
import argparse
import json
from pathlib import Path
from random import Random, SystemRandom
import re
from secrets import token_hex
from statistics import mean
import sys


WEIGHTS = (35, 25, 15, 15, 10)
DIMS = ("准确", "自然", "人物", "语境", "术语")
IDENTITY = ("scene", "branch", "source", "speaker", "kind")


def require(condition, message):
    if not condition:
        raise ValueError(message)


def rows(file):
    with file.open(encoding="utf-8-sig") as stream:
        for n, line in enumerate(stream, 1):
            if line.strip():
                obj = json.loads(line)
                require(isinstance(obj, dict), f"第 {n} 行不是对象")
                yield obj


def write_rows(path, entries):
    with path.open("x", encoding="utf-8") as stream:
        for entry in entries:
            print(json.dumps(entry, ensure_ascii=False), file=stream)


def label(value):
    return isinstance(value, str) and value.strip() and value.isprintable()


def natural(value):
    return type(value) is int and value >= 0


def read_arm(path):
    data = {}
    name = None
    for row in rows(path):
        meta = {field: row[field] for field in ("arm", "model", "version")}
        require(all(label(v) for v in meta.values()), "缺少有效的模型、实验组或版本")
        require(name is None or name == meta, "同一结果文件含不同实验组、模型或版本")
        name = meta
        i = row["id"]
        require(natural(i) and i not in data, "原文编号重复或无效")
        require(isinstance(row["scene"], str) and natural(row["branch"]), "场景或分支无效")
        require(label(row["kind"]) and (row["speaker"] is None or isinstance(row["speaker"], str)),
                "文本类型或说话人无效")
        for field in ("source", "target"):
            require(isinstance(row[field], str) and row[field].strip(), "原文或译文为空")
        data[i] = row
    require(data, "实验组没有译文")
    return name, data


def groups(reference):
    """Run-length grouping avoids merging separated scenes or interleaving branches."""
    group = []
    for i in sorted(reference):
        row = reference[i]
        if group:
            prev = reference[group[-1]]
            if (len(group) >= 10 or group[-1] + 1 != i or
                    (row["scene"], row["branch"]) != (prev["scene"], prev["branch"])):
                yield group
                group = []
        group.append(i)
    if group:
        yield group


def prepare(args):
    require(2 <= len(args.files) <= 12, "每次盲评支持 2 至 12 个候选组")
    arms, datasets = [], []
    for file in args.files:
        meta, data = read_arm(file)
        require(not any(arm["model"] == meta["model"] and arm["arm"] == meta["arm"] for arm in arms),
                "同一模型的实验组重复")
        if datasets:
            ref = datasets[0]
            require(ref.keys() == data.keys(), "各组原文编号不完整")
            for i in ref:
                require(all(ref[i][key] == data[i][key] for key in IDENTITY), f"原文 {i} 或语境不一致")
        arms.append(meta)
        datasets.append(data)
    rng = SystemRandom() if args.seed is None else Random(args.seed)
    review_id = token_hex(16)  # Always unique per preparation, even with seeded shuffling.
    cases, answers, blank = [], [], []
    reference = datasets[0]
    for number, ids in enumerate(groups(reference)):
        order = list(range(len(arms)))
        rng.shuffle(order)
        items = [dict(id=k, source=reference[i]["source"], speaker=reference[i]["speaker"],
                      kind=reference[i]["kind"]) for k, i in enumerate(ids)]
        candidates = [dict(id=k, targets=[datasets[pos][i]["target"] for i in ids])
                      for k, pos in enumerate(order)]
        cases.append(dict(reviewId=review_id, id=number, items=items, candidates=candidates))
        head = reference[ids[0]]
        answers.append(dict(id=number, order=order, rows=ids, scene=head["scene"], branch=head["branch"]))
        blank.append(dict(reviewId=review_id, id=number,
                          scores=[dict(id=k, values=[None]*len(DIMS), reason="") for k in range(len(order))]))
    args.out.mkdir(parents=True, exist_ok=False)
    write_rows(args.out / "key.json", [dict(reviewId=review_id, arms=arms, questions=answers)])
    write_rows(args.out / "questions.jsonl", cases)
    write_rows(args.out / "scores-template.jsonl", blank)
    print(f"{len(arms)} 组，共 {len(reference)} 条原文，生成 {len(cases)} 道匿名题。"
          "请将 key.json 留在本机。按准确、自然、人物、语境、术语顺序打 0–10 分并写简评。")


def indexed(items, count):
    require(isinstance(items, list) and len(items) == count, "候选项数量不符")
    result = {}
    for item in items:
        i = item["id"]
        require(natural(i) and i < count and i not in result, "候选编号重复或越界")
        result[i] = item
    return [result[k] for k in range(count)]


def read_grades(args, questions, count, review_id):
    seen, graded = set(), {}
    for result in rows(args.scores):
        require(result.get("reviewId") == review_id, "评测编号缺失或不一致，请使用同一轮的评分和编号对照表")
        q = result["id"]
        require(natural(q) and q < len(questions) and q not in seen, "题号重复或越界")
        seen.add(q)
        candidates = indexed(result["scores"], count)
        if args.partial and all(c["values"] == [None]*len(DIMS) and c.get("reason") == ""
                                for c in candidates):
            continue
        scores = {}
        for pos, answer in zip(questions[q]["order"], candidates):
            values = answer["values"]
            require(isinstance(values, list) and len(values) == len(DIMS) and
                    all(natural(v) and v <= 10 for v in values), f"题目 {q} 应填写五个 0–10 整数")
            require(isinstance(answer["reason"], str) and answer["reason"].strip(),
                    f"题目 {q} 缺少简评")
            scores[pos] = values
        graded[q] = scores
    require(graded, "暂无完整评分")
    require(args.partial or len(graded) == len(questions), "评分不完整，人工抽查可用 --partial")
    return graded


def weighted(scores):
    # Compare integer hundredths to avoid floating point tie-breaking.
    return sum(w * v for w, v in zip(WEIGHTS, scores))


def escape(text):
    return text.replace("\\", "\\\\").replace("|", "\\|").replace("<", "&lt;").replace(">", "&gt;")


def report(args):
    key = json.loads(args.key.read_text(encoding="utf-8-sig"))
    review_id = key["reviewId"]
    require(isinstance(review_id, str) and re.fullmatch(r"[a-f0-9A-F]{32}", review_id), "评测编号无效")
    arms = key["arms"]
    count = len(arms)
    require(isinstance(arms, list) and 2 <= count <= 12, "映射文件实验组数异常")
    require(all(all(label(a[field]) for field in ("arm", "version", "model")) for a in arms),
            "映射中的实验组元数据不完整")
    require(len({(a["model"], a["arm"]) for a in arms}) == count, "映射文件含重复实验组")
    questions = indexed(key["questions"], len(key["questions"]))
    for q in questions:
        order = q["order"]
        require(isinstance(order, list) and all(natural(i) for i in order)
                and sorted(order) == list(range(count)), "匿名映射不完整")
    baseline = {a["model"]: i for i, a in enumerate(arms) if a["arm"] == args.baseline}
    require(baseline, "未找到基准组，请检查 --baseline")
    results = read_grades(args, questions, count, review_id)
    head = " | ".join(f"{dim} {weight}%" for dim, weight in zip(DIMS, WEIGHTS))
    lines = [
        "# 翻译盲评",
        "",
        f"已评 {len(results)}/{len(questions)} 题。每题等权，满分 10。"
        f"综合胜/平/负与准确分变化按同模型的 {escape(args.baseline)} 组比较。"
        "缺少同模型基准时不作比较。",
        "",
        f"| 模型 | 组别 | 版本 | {head} | 加权均分 | 胜/平/负 | 准确分变化 |",
        "|"+ "---|"*(6+len(DIMS)),
    ]
    for i, arm in enumerate(arms):
        dims = [mean(g[i][k] for g in results.values()) for k in range(len(DIMS))]
        avg = mean(weighted(g[i]) for g in results.values()) / 100
        ref = baseline.get(arm["model"])
        wdl = delta = "—"
        if ref is not None and i != ref:
            gaps = [weighted(g[i]) - weighted(g[ref]) for g in results.values()]
            wdl = f"{sum(d>0 for d in gaps)}/{gaps.count(0)}/{sum(d<0 for d in gaps)}"
            delta = f"{mean(g[i][0]-g[ref][0] for g in results.values()):+.2f}"
        fields = [escape(arm[item]) for item in ("model", "arm", "version")]
        fields.extend(f"{v:.2f}" for v in [*dims, avg])
        lines.append("| " + " | ".join([*fields, wdl, delta]) + " |")
    text = "\n".join(lines) + "\n"
    if args.out:
        with args.out.open("x", encoding="utf-8") as stream:
            stream.write(text)
    else:
        print(text, end="")


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(required=True)
    p = commands.add_parser("prepare", help="对齐译文，生成随机匿名题、编号对照表和评分空表")
    p.add_argument("files", nargs="+", type=Path)
    p.add_argument("--out", required=True, type=Path, help="新目录")
    p.add_argument("--seed", type=int, help="仅用于复现单测，正式盲评请省略")
    p.set_defaults(run=prepare)
    p = commands.add_parser("report", help="按模型汇总已完成的评分")
    p.add_argument("--key", required=True, type=Path)
    p.add_argument("--scores", required=True, type=Path)
    p.add_argument("--out", type=Path)
    p.add_argument("--baseline", default="A")
    p.add_argument("--partial", action="store_true", help="允许跳过整道未评题目，仍须为该题所有候选评分")
    p.set_defaults(run=report)
    args = parser.parse_args()
    try:
        args.run(args)
    except (OSError, ValueError, TypeError, KeyError, IndexError) as error:
        parser.error(f"无法处理评测文件。{error}")


if __name__ == "__main__":
    main()
