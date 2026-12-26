"""Check the packaging allow-list and release digest without running the SDK."""
from pathlib import Path
import unittest

from sdk import files


class TrustedSubset(unittest.TestCase):
    def test_only_pinned_sdk_components(self):
        sdk = Path(__file__).resolve().parents[2] / ".tools" / "renpy-8.6.2-sdk"
        packaged = files(sdk)
        self.assertIn("renpy.py", packaged)
        self.assertIn("LICENSE.txt", packaged)
        self.assertIn("lib/py3-windows-x86_64/libpython3.12.dll", packaged)
        self.assertNotIn("lib/py3-windows-x86_64/zsync.exe", packaged)
        self.assertFalse(any("__pycache__" in p or "launcher/" in p for p in packaged))
        self.assertEqual(len(set(packaged)),len(packaged))


if __name__ == "__main__":
    unittest.main()

