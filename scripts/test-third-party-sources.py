"""Offline source archive tests, using the official downloads in the D: cache."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parents[1]


class SourceArchive(unittest.TestCase):
    def test_notices_name_the_companion_download_and_runtime_terms(self):
        import third_party
        packages = third_party.rust_packages()
        folder = next(path for (name, _), (path, _) in packages.items() if name == "webview2-com-sys")
        output = third_party.notices(folder / "x64/WebView2Loader.dll")
        catalog = json.loads(output["licenses/index.json"])
        version = json.loads((ROOT / "apps/desktop/src-tauri/tauri.conf.json").read_bytes())["version"]
        expected = f"DropLingo-{version}-third-party-sources.zip"
        self.assertEqual(catalog.get("source_archive"), expected)
        notice = output["THIRD_PARTY_NOTICES.txt"].decode("utf-8-sig")
        for item in (expected, "worker/PYTHON-LICENSE.txt", "prism.dll", "certifi",
                     "COPYING.RUNTIME", "vcruntime140.dll", "https://github.com/long-yi-2019/DropLingo/releases"):
            self.assertIn(item, notice[:1800])

    def test_delivered_sources_cover_the_runtime_and_locked_mpl_packages(self):
        with tempfile.TemporaryDirectory(dir=ROOT / "target") as work:
            subprocess.run([sys.executable, "-B", ROOT / "scripts/third_party.py",
                            "--sources", "--output", work], cwd=ROOT, check=True)
            version = json.loads((ROOT / "apps/desktop/src-tauri/tauri.conf.json").read_bytes())["version"]
            archive = Path(work) / f"DropLingo-{version}-third-party-sources.zip"
            self.assertTrue(archive.is_file(), "no corresponding third-party sources")
            checksum = Path(str(archive) + ".sha256").read_text("ascii")
            self.assertEqual(checksum.split(), [hashlib.sha256(archive.read_bytes()).hexdigest(), archive.name])
            with ZipFile(archive) as z:
                self.assertIsNone(z.testzip())
                names = set(z.namelist())
                self.assertEqual(len(names), len(z.namelist()))
                for name in ("renpy/renpy/pygame/display.pyx", "renpy/setup.py",
                             "renpy-build/tasks/fribidi.py", "renpy-build/tasks/ffmpeg.py",
                             "renpy-build/source/ffmpeg-4.3.1.tar.gz", "renpy-build/source/fribidi-1.0.7.tar.bz2",
                             "renpy-build/patches/ffmpeg-4.3.1-sse.diff", "prism-0.18.3.tar.gz",
                             "certifi-2026.10.23.tar.gz", "rust/cssparser-0.38.0.crate",
                             "rust/cssparser-macros-0.7.1.crate", "rust/dtoa-short-0.3.5.crate",
                             "rust/option-ext-0.2.0.crate", "rust/selectors-0.41.0.crate", "README.txt"):
                    self.assertIn(name, names)
                self.assertFalse(any("/the_question/" in p or "/tutorial/" in p or
                                     p.endswith((".exe", ".dll", ".pyc", ".rpyc")) for p in names))
                manifest = json.loads(z.read("sources.json"))
                self.assertEqual(manifest["version"], version)
                self.assertEqual(set(manifest["files"]), names - {"sources.json"})
                self.assertNotIn(str(ROOT).encode(), z.read("sources.json"))
                for name, expected in manifest["files"].items():
                    self.assertEqual(hashlib.sha256(z.read(name)).hexdigest(), expected, name)


if __name__ == "__main__":
    unittest.main()
