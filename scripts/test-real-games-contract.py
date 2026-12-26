"""Integration contract for the local, source-only third-party game fixtures."""
from pathlib import Path
import runpy
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]


class SourceFixtures(unittest.TestCase):
    def test_screenshot_waits_for_typewriter(self):
        # Ace renders only six characters before our original 0.4s capture.
        harness = runpy.run_path(str(ROOT / "scripts/test-real-games.py"))
        import inspect
        body = inspect.getsource(harness["play"])
        for marker in ('screenshot "first-', 'screenshot "ending-'):
            self.assertIn("pause 2.0\n    " + marker, body)

    def test_sdk_only_works_without_downloading_ace(self):
        harness = runpy.run_path(str(ROOT / "scripts/test-real-games.py"))
        sdk = ROOT / ".tools/renpy-8.6.2-sdk"
        with tempfile.TemporaryDirectory(dir=ROOT / "target", prefix="v041-test-") as folder:
            target = Path(folder) / "copies"
            harness["prepare"](target, sdk, target / "missing", game_name="question")
            self.assertFalse((target / "ace").exists())
            self.assertTrue((target / "question/game/script.rpy").exists())

    def test_every_route_has_a_distinct_end_check_and_test_translation(self):
        harness = runpy.run_path(str(ROOT / "scripts/test-real-games.py"))
        for name, routes in harness["ROUTES"].items():
            endings = harness["ENDINGS"][name]
            self.assertGreaterEqual(len(routes), 2)
            self.assertEqual(len(set(endings)), len(routes))
            for line in endings:
                self.assertNotEqual(harness["PROBES"][name][line], line)

    def test_sources_are_immutable_and_story_languages_are_correct(self):
        harness = runpy.run_path(str(ROOT / "scripts/test-real-games.py"))
        sdk = ROOT / ".tools/renpy-8.6.2-sdk"
        ace = ROOT / ".tools/v041/ace/ace_in_another_world"
        with tempfile.TemporaryDirectory(dir=ROOT / "target", prefix="v041-test-") as folder:
            target = Path(folder) / "copies"
            harness["prepare"](target, sdk, ace)
            jp = (target / "question/game/script.rpy").read_text(encoding="utf-8")
            self.assertIn("こんにちは、授業は？", jp)
            self.assertIn("今すぐ彼女に聞いてみよう", jp)
            self.assertNotIn("How was class?", jp)
            self.assertEqual((target / "ace/game/script.rpy").read_bytes(),
                             (ace / "game/script.rpy").read_bytes())
            self.assertFalse(list(target.rglob("*.rpyc")))
            with self.assertRaises(FileExistsError):
                harness["prepare"](target, sdk, ace)


if __name__ == "__main__":
    unittest.main()
