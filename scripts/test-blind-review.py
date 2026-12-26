"""Offline contract tests for the local review tools."""
from pathlib import Path
from tempfile import TemporaryDirectory
import json
import subprocess
import sys
import unittest

SCRIPT = Path(__file__).with_name("blind-review.py").resolve()


def write(path, rows):
    path.write_text("".join(json.dumps(row) + "\n" for row in rows), encoding="utf-8")


def read(path):
    return [json.loads(line) for line in path.read_text(encoding="utf-8").splitlines()]


class Review(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory(dir=SCRIPT.parents[1] / "target")
        self.addCleanup(tmp.cleanup)
        self.directory = Path(tmp.name)
        self.files = []
        self.out = self.directory / "盲评"
        for arm in ("A", "C"):
            rows = [dict(model="private-model", arm=arm, version="0.4.1", scene="private-scene",
                         branch=0 if i < 11 else 1, id=i, source=f"line{i}", target=f"{arm}{i}",
                         kind="Dialogue", speaker=None) for i in range(13)]
            path = self.directory / (arm + ".jsonl")
            write(path, rows if arm == "A" else reversed(rows))
            self.files.append(path)

    def cli(self, *args, success=True):
        result = subprocess.run([sys.executable, "-X", "utf8", SCRIPT, *args],
                                capture_output=True, encoding="utf-8")
        self.assertEqual(result.returncode, 0 if success else 2, result.stderr)
        self.assertNotIn("Traceback", result.stderr)
        return result.stdout

    def prepare(self, success=True):
        self.cli("prepare", *self.files, "--out", self.out, "--seed", "73", success=success)

    def report(self, scores, *args, success=True):
        path = self.directory / "scores.jsonl"
        write(path, scores)
        return self.cli("report", "--key", self.out / "key.json", "--scores", path,
                        *args, success=success)

    def test_alignment_anonymity_grouping_and_weighted_wins(self):
        self.prepare()
        questions = read(self.out / "questions.jsonl")
        scores = read(self.out / "scores-template.jsonl")
        self.assertEqual([len(q["items"]) for q in questions], [10, 1, 2])
        self.assertNotIn("private", json.dumps(questions))
        self.assertNotIn("private", json.dumps(scores))
        self.assertNotIn("line0", (self.out / "key.json").read_text(encoding="utf-8"))
        for q, s in zip(questions, scores):
            self.assertEqual(s["id"], q["id"])
            self.assertEqual([item["id"] for item in q["items"]], list(range(len(q["items"]))))
            for i, candidate in enumerate(q["candidates"]):
                arm = candidate["targets"][0][0]
                self.assertEqual(candidate["id"], i)
                self.assertEqual(candidate["targets"], [arm + x["source"][4:] for x in q["items"]])
                self.assertEqual(s["scores"][i]["values"], [None] * 5)
                s["scores"][i].update(values=[5] * 5 if arm == "A" else [10, 8, 6, 4, 2], reason="已检查")
            s["scores"].reverse()
        report = self.report(reversed(scores))
        self.assertIn("7.20", report)
        self.assertIn("3/0/0", report)
        self.assertIn("+5.00", report)
        self.assertIn("private-model", report)
        self.assertIn("5.00", report)
        self.assertNotIn("line0", report)
        self.prepare(success=False)

    def test_unaligned_or_ambiguous_arms_rejected(self):
        path = self.files[1]
        original = read(path)
        for broken in (original[1:], [*original, original[0]],
                       [dict(original[0], branch=5), *original[1:]],
                       [dict(original[0], source="different"), *original[1:]],
                       [dict(original[0], arm="D"), *original[1:]],
                       [dict(row, arm="A") for row in original]):
            write(path, broken)
            self.prepare(success=False)
            self.assertFalse(self.out.exists())

    def test_missing_answers_never_count_as_zero_and_bad_scores_are_rejected(self):
        self.prepare()
        answers = read(self.out / "scores-template.jsonl")
        self.report(answers, success=False)
        self.report(answers, "--partial", success=False)
        for candidate in answers[0]["scores"]:
            candidate.update(values=[8] * 5, reason="ok")
        self.report(answers, success=False)
        self.assertIn("1/3", self.report(answers, "--partial"))
        self.assertIn("1/3", self.report(answers[:1], "--partial"))
        self.report([answers[0], answers[0]], "--partial", success=False)
        self.report([dict(answers[0], id=99)], "--partial", success=False)
        first = answers[0]["scores"][0]
        for bad in [[True]*5, [8]*4, [11]*5, [-1]*5, [None,7,7,7,7], [9.1]*5]:
            first["values"] = bad
            self.report(answers, "--partial", success=False)
        first.update(values=[8]*5, id=1)
        self.report(answers, "--partial", success=False)

    def test_judge_and_preparer_share_the_candidate_limit(self):
        for i in range(11):
            arm = self.directory / f"extra-{i}.jsonl"
            write(arm, (dict(r, model=f"model-{i}") for r in read(self.files[0])))
            self.files.append(arm)
        self.prepare(success=False)

    def test_review_id_binds_every_score_and_question_to_one_preparation(self):
        self.prepare()
        old = self.out
        answers = read(old / "scores-template.jsonl")
        for answer in answers:
            for score in answer["scores"]:
                score.update(values=[8]*5, reason="ok")
        self.report(answers)
        self.out = self.directory / "第二轮"
        self.prepare()
        self.report(answers, success=False)
        self.report(answers[:1], "--partial", success=False)
        ids = []
        for directory in (old, self.out):
            key = read(directory / "key.json")[0]
            ids.append(key["reviewId"])
            self.assertRegex(ids[-1], r"^[a-f0-9]{32}$")
            for file in ("questions.jsonl", "scores-template.jsonl"):
                self.assertEqual({r["reviewId"] for r in read(directory / file)}, {ids[-1]})
        self.assertNotEqual(*ids)
        template = read(self.out / "scores-template.jsonl")
        ok = dict(answers[0], reviewId=ids[1])
        self.report([ok, answers[1]], "--partial", success=False)
        self.report([ok, dict(template[1], reviewId=ids[0])], "--partial", success=False)
        del ok["reviewId"]
        self.report([ok], "--partial", success=False)
        key["reviewId"] = "Ｇ" * 32
        write(self.out / "key.json", [key])
        self.report([dict(ok, reviewId=key["reviewId"])], "--partial", success=False)

    def test_separate_baselines_and_ties_for_each_model(self):
        for file in self.files.copy():
            alt = file.with_name("alt-" + file.name)
            write(alt, (dict(r, model="second", target="alt-" + r["target"]) for r in read(file)))
            self.files.append(alt)
        self.prepare()
        scores = read(self.out / "scores-template.jsonl")
        for s, q in zip(scores, read(self.out / "questions.jsonl")):
            for r, candidate in zip(s["scores"], q["candidates"]):
                target = candidate["targets"][0]
                value = 5 if target.startswith("alt-") else 1 if target.startswith("C") else 3
                r.update(values=[value]*5, reason="ok")
        report = self.report(scores)
        self.assertIn("0/0/3", report)
        self.assertIn("0/3/0", report)
        self.assertIn("-2.00", report)


if __name__ == "__main__":
    unittest.main()
