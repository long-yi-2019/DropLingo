"""Check the packaging allow-list and release digest without running the SDK."""
from pathlib import Path
import unittest

from sdk import files


class TrustedSubset(unittest.TestCase):
    def test_sdk_uses_windows_shader_compiler_instead_of_bundling_a_copy(self):
        sdk = Path(__file__).resolve().parents[2] / ".tools" / "renpy-8.6.2-sdk"
        system_dll = "lib/py3-windows-x86_64/d3dcompiler_47.dll"
        self.assertTrue((sdk / system_dll).is_file())
        self.assertFalse(any(name.casefold() == system_dll for name in files(sdk)))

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

