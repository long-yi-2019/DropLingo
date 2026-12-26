"""Release notice tests. Needs the locked Windows build, worker and SDK, no network."""
from hashlib import sha256
from io import BytesIO
import json
from pathlib import Path
import tempfile
import unittest
import warnings
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parents[1]
LOADER = ROOT / "apps/desktop/src-tauri/target/release/WebView2Loader.dll"


class ReleaseNotices(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        from third_party import notices
        cls.output = notices(LOADER)

    def test_runtime_notices_and_build_sources_are_accounted_for(self):
        self.assertIn("licenses/index.json", self.output)
        catalog = json.loads(self.output["licenses/index.json"])
        rows = {row["name"]: row for row in catalog["components"]}
        for name in ("tauri", "serde", "webview2-com-sys", "selectors", "tauri-plugin",
                     "react", "lucide-react", "tailwindcss", "@tauri-apps/plugin-dialog",
                     "WebView2Loader.dll", "Rust standard library", "Noto Sans SC",
                     "unrpyc", "CPython", "Ren'Py", "SQLite"):
            self.assertIn(name, rows)
            self.assertTrue(rows[name]["source"].startswith("https://"))
            self.assertTrue(rows[name]["files"])
        for name in ("vitest", "jsdom", "@types/react", "objc2", "webkit2gtk"):
            self.assertNotIn(name, rows)
        self.assertTrue(catalog["review"])
        summary = self.output["THIRD_PARTY_NOTICES.txt"].decode("utf-8")
        for term in ("GPL-3.0-only", "LICENSE", "PATCH-EXCEPTION.txt"):
            self.assertIn(term, "\n".join(catalog["review"]))
            self.assertIn(term, summary[:1000])
        self.assertIn("LGPL", summary)
        self.assertIn("https://www.renpy.org/doc/html/license.html", summary)
        self.assertNotIn(str(ROOT), summary)
        self.assertNotIn(str(ROOT), json.dumps(catalog, ensure_ascii=False))

        def texts(name):
            return b"\n".join(self.output[k] for k in rows[name]["files"])
        self.assertIn(b"Bill Avery", texts("webview2-com"))
        self.assertIn(b"Microsoft Corporation", texts("WebView2Loader.dll"))
        self.assertIn(b"Edward Barnard", texts("plist"))
        self.assertIn(b"Permission is hereby granted", texts("@tauri-apps/plugin-dialog"))
        self.assertIn(b"Mozilla Public License Version", texts("selectors"))
        self.assertIn(b"Copyright", texts("react"))

    def test_all_notice_files_present_once_and_immutable(self):
        from third_party import verify_notices
        files = dict(self.output)
        files["WebView2Loader.dll"] = LOADER.read_bytes()
        for name, source in (
            ("assets/fonts/OFL.txt", "assets/fonts/OFL.txt"),
            ("replay/sdk/LICENSE.txt", ".tools/renpy-8.6.2-sdk/LICENSE.txt"),
            ("worker/PYTHON-LICENSE.txt", "target/worker/PYTHON-LICENSE.txt"),
            ("worker/UNRPYC-LICENSE.txt", "target/worker/UNRPYC-LICENSE.txt"),
        ):
            files[name] = (ROOT / source).read_bytes()

        def check(entries):
            stream = BytesIO()
            with ZipFile(stream, "w") as bundle:
                for key, data in entries.items():
                    bundle.writestr(key, data)
            with ZipFile(stream) as bundle:
                verify_notices(bundle)

        check(files)
        text = next(name for name in self.output if name.startswith("licenses/") and name.endswith(".txt"))
        self.assertEqual(text, "licenses/" + sha256(files[text]).hexdigest() + ".txt")
        for name in (text, "THIRD_PARTY_NOTICES.txt", "licenses/index.json", "assets/fonts/OFL.txt"):
            with self.subTest(name=name), self.assertRaises(ValueError):
                check({**files, name: b"truncated"})
        with self.assertRaises(ValueError):
            check({k: v for k, v in files.items() if k != text})

    def test_duplicate_loader_cannot_hide_behind_a_valid_last_entry(self):
        from third_party import RUNTIME, verify_notices
        files = dict(self.output)
        files.update({name: src.read_bytes() for name, src in RUNTIME.items()})
        stream = BytesIO()
        with ZipFile(stream, "w") as bundle, warnings.catch_warnings():
            warnings.simplefilter("ignore", UserWarning)
            bundle.writestr("WebView2Loader.dll", b"wrong")
            bundle.writestr("WebView2Loader.dll", LOADER.read_bytes())
            for name, data in files.items():
                bundle.writestr(name, data)
        with ZipFile(stream) as bundle, self.assertRaisesRegex(ValueError, "WebView2Loader"):
            verify_notices(bundle)

    def test_wrong_loader_never_inherits_another_loaders_notice(self):
        from third_party import notices
        with tempfile.TemporaryDirectory(dir=ROOT / "target") as tmp:
            dll = Path(tmp) / "WebView2Loader.dll"
            dll.write_bytes(b"unverified version")
            with self.assertRaisesRegex(ValueError, "WebView2Loader"):
                notices(dll)


if __name__ == "__main__":
    unittest.main()
