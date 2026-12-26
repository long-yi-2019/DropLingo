"""Generated data only. No service calls or game files required."""
import json
from pathlib import Path
from random import Random
from tempfile import TemporaryDirectory
import unittest

import lycoris_review as review


def samples():
    entries = []
    for i in range(500):
        source = "Repeated!" if i in (0, 1) else f"word {i}</script>"
        entries.append(dict(id=i, scene="private scene", branch=i // 10,
                            kind="Interface" if i >= 450 else "Dialogue",
                            speaker=None, source=source, target=f"译稿{i}"))
    return entries


class Review(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory(dir=Path(__file__).resolve().parents[1] / "target")
        self.addCleanup(temp.cleanup)
        self.folder = Path(temp.name) / "questions"
        self.pairs = samples()
        self.old = {x["source"]: "原来" + x["source"] for x in self.pairs}
        self.new = {k: "更新" + k for k in self.old}

    def prepare(self):
        review.prepare(self.pairs, self.old, self.new, self.folder, rng=Random(91))
        file = self.folder / "holdout"
        key = json.loads((file / "key.json").read_text("utf8"))
        questions = review.json_lines(file / "questions.jsonl")
        return key, questions

    def test_frozen_groups_exclude_shared_text_and_separated_scenes(self):
        split = review.select(self.pairs)
        self.assertEqual([len(split[k]) for k in ("dev", "holdout")], [10, 20])
        sources = {}
        for part, groups in split.items():
            sources[part] = {r["source"] for group in groups for r in group}
            for group in groups:
                self.assertEqual(len(group), 10)
                self.assertEqual(len({(row["scene"], row["branch"]) for row in group}), 1)
        self.assertFalse(sources["dev"] & sources["holdout"])
        self.assertEqual(split, review.select(list(reversed(self.pairs))))

    def test_keep_narration_in_both_splits_without_repeated_neighbours(self):
        self.pairs[11]["kind"] = "Narration"
        self.pairs[10]["source"] = "Shared pause"
        self.pairs[300]["source"] = "Shared pause"
        self.pairs[308]["source"] = "Shared pause"
        for row in self.pairs[301:308]:
            row["kind"] = "Narration"
        samples = review.select(self.pairs)
        for groups in samples.values():
            self.assertTrue(any(row["kind"] == "Narration" for group in groups for row in group))
        self.assertIn(self.pairs[301:308], samples["holdout"])

    def test_anonymous_mirrors_and_display_escape(self):
        key, questions = self.prepare()
        self.assertEqual(len(questions), 120)
        self.assertEqual([q["id"] for q in questions], list(range(120)))
        html = (self.folder / "holdout/review.html").read_text("utf8")
        for marker in ("private scene", '"native"', '"old"', '"new"', "https://", "</script></script>"):
            self.assertNotIn(marker, html)
            self.assertNotIn(marker, json.dumps(questions, ensure_ascii=False))
        self.assertNotIn("word 0</script>", html)
        self.assertIn("default-src 'none'", html)
        self.assertIn("严重错误", html)
        for pair in key["comparisons"]:
            i, j = pair["questions"]
            self.assertEqual(questions[i]["items"], questions[j]["items"])
            self.assertEqual(questions[i]["candidates"][0]["targets"], questions[j]["candidates"][1]["targets"])
            self.assertEqual(questions[i]["candidates"][1]["targets"], questions[j]["candidates"][0]["targets"])
            self.assertEqual(len(questions[i]["items"]), 10)
            self.assertEqual(set(questions[i]["items"][0]), {"id", "source", "kind", "speaker"})

    def test_occurrences_keep_different_references_for_identical_english(self):
        pair = self.pairs[:2]
        q = review.question(pair, ["native", "old"], self.old, self.new)
        self.assertNotEqual(*q["candidates"][0]["targets"])
        self.assertEqual(*q["candidates"][1]["targets"])

    def test_bad_inputs_fail_before_writing(self):
        self.pairs[0]["id"] = 1
        with self.assertRaises(ValueError):
            self.prepare()
        self.pairs[0]["id"] = 0
        self.old = {}
        with self.assertRaises(ValueError):
            self.prepare()
        self.assertFalse(self.folder.exists())

    def test_mirror_weighted_scores_and_unique_severe_incidents(self):
        self.new = self.old.copy()
        key, qs = self.prepare()
        self.assertEqual(len(qs), 80)
        scores = []
        for q in qs:
            grades = []
            for c in q["candidates"]:
                native = c["targets"][0].startswith("译稿")
                grades.append(dict(id=c["id"], values=[10, 0, 0, 0, 0] if native else [0, 10, 0, 0, 0],
                                   severe=[] if native else [1], reason="证据"))
            scores.append(dict(reviewId=q["reviewId"], id=q["id"], scores=grades))
        report = review.report(key, scores)
        self.assertEqual(report["pairs"]["native-old"]["wins"], 20)
        self.assertEqual(report["pairs"]["native-old"]["meanGap"], 1.5)
        self.assertEqual(report["pairs"]["old-new"]["identical"], 20)
        self.assertEqual(report["pairs"]["old-new"]["ties"], 20)
        self.assertEqual(report["severe"]["old"], 20)
        with self.assertRaises(ValueError):
            review.report(key, scores[:-1])
        with self.assertRaises(ValueError):
            review.report(key, scores + [scores[1]])
        scores[0]["scores"][0]["severe"] = [10]
        with self.assertRaises(ValueError):
            review.report(key, scores)
        scores[0]["scores"][0]["severe"] = []
        scores[0]["reviewId"] = "other"
        with self.assertRaises(ValueError):
            review.report(key, scores)


if __name__ == "__main__":
    unittest.main()
