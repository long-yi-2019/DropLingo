"""Offline checks for the paired prompt-cache experiment."""
import json
import sqlite3
import tempfile
import unittest
import cache_trial
from pathlib import Path
from cache_trial import ROOT, paired, summary, record, profile


class Trial(unittest.TestCase):
    def test_first_and_repeat_are_counterbalanced(self):
        seq = list(paired(["en", "ja"]))
        self.assertEqual(seq, [("en","old",1),("ja","new",1),("en","new",1),("ja","old",1),
                              ("en","new",2),("ja","old",2),("en","old",2),("ja","new",2)])

    def test_only_known_cache_denominator_and_exclude_analysis_from_body(self):
        rows = [("translate", 1000, 90, 600, 20), ("translate", 900, 10, None, 30),
                ("review", 200, 30, 0, 15), ("analyze", 4000, 40, 4000, 5),
                ("polish", 700, 12, 40, 50)]
        result = summary(rows)
        self.assertEqual(result["body"]["rate"], 50)
        self.assertEqual(result["body"]["miss"], 600)
        self.assertEqual(result["body"]["unknown_input"], 900)
        self.assertEqual(result["body"]["output"],130)
        self.assertEqual(result["total"]["calls"],5)
        self.assertIsNone(summary(rows[1:2])["body"]["rate"])
        with self.assertRaises(ValueError):
            summary([("translate",400,10,200,None)])

    def test_account_for_failed_attempts_and_allow_only_same_job_to_resume(self):
        with tempfile.TemporaryDirectory(dir=ROOT/"target") as scratch:
            d=Path(scratch)
            db=sqlite3.connect(d/"usage.db")
            db.execute("CREATE TABLE requests(id INTEGER PRIMARY KEY, task TEXT,input INTEGER, output INTEGER,cached INTEGER,ms INTEGER)")
            def insert():
                db.execute("INSERT INTO requests(task,input,output,cached,ms) VALUES ('translate',100,50,50,5)")
                db.commit()
            insert()
            a=record(d,"en-old-1",0,123,1)
            self.assertEqual(a["to"],1)
            insert()
            b=record(d,"en-old-1",1,98,0)
            self.assertEqual(b["from"],1)
            self.assertEqual(b["ms"],221)
            self.assertEqual(b["total"]["calls"],2)
            self.assertEqual(b["total"]["input"],200)
            self.assertEqual(len(json.loads((d/"results.json").read_text("utf-8"))),1)
            db.close()

    def test_prefix_includes_system_and_respects_message_boundaries(self):
        trace=[('甲','a'), ('甲','ab'), ('甲a','b'), ('乙','ab')]
        self.assertEqual(cache_trial.prefix_metrics(trace),
                         {"pairs":3,"shared_bytes":7,"message_bytes":19,"systems":3})
        self.assertEqual(cache_trial.prefix_metrics([])["pairs"],0)

    def test_resume_keeps_the_same_service_budget_and_approved_profile(self):
        with tempfile.TemporaryDirectory(dir=ROOT/"target") as folder:
            d=Path(folder)
            terms={"en":{"terms":[],"world":"港口"}}
            cfg=dict(live=False, model=None,host=None,calls=100,tokens=100000)
            from argparse import Namespace
            cache_trial.check_run(d,Namespace(**cfg),terms)
            cache_trial.check_run(d,Namespace(**cfg),{"ja":{"terms":[],"world":"夜"}})
            cache_trial.check_run(d,Namespace(**cfg),terms)
            self.assertNotIn("港口",(d/"comparison.json").read_text("utf8"))
            for patch in ({"live":True},{"tokens":123},{"model":"other"}):
                with self.assertRaises(ValueError):
                    cache_trial.check_run(d,Namespace(**{**cfg,**patch}),terms)
            with self.assertRaises(ValueError):
                cache_trial.check_run(d,Namespace(**cfg),{"en":{"terms":[],"world":"白昼"}})

    def test_profile_allows_only_confirmed_context(self):
        with self.assertRaises(ValueError):
            profile({"world":"sample","terms":[],"model":"changed"})
        self.assertEqual(profile({"world":"sample","terms":[]})["terms"],[])


if __name__=="__main__":
    unittest.main()
