"""Portable release checks, using generated files and no model or build tools."""
from hashlib import sha256
from pathlib import Path
import runpy
import tempfile
import unittest
from unittest.mock import patch
import warnings
from zipfile import ZipFile, ZipInfo

import package

check = runpy.run_path(str(Path(__file__).with_name("test-package.py")))["check"]
VERSION = "1.0.0-rc.1"
NAME = f"DropLingo-{VERSION}-windows-x64.zip"


class ReleaseGate(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(dir=package.ROOT / "target")
        self.addCleanup(tmp.cleanup)
        self.archive = Path(tmp.name) / NAME
        self.checksum = self.archive.with_suffix(".zip.sha256")
        self.licenses = {"LICENSE": b"GPL-3.0-only\n", "PATCH-EXCEPTION.txt": b"patch output\n"}
        for name, data in self.licenses.items():
            (self.archive.parent / name).write_bytes(data)
        root = patch.object(package, "ROOT", self.archive.parent)
        root.start()
        self.addCleanup(root.stop)

    def sample(self, extra=(), desktop="DropLingo.exe", licenses=None):
        with ZipFile(self.archive, "w") as bundle, warnings.catch_warnings():
            warnings.simplefilter("ignore", UserWarning)
            for name in (desktop, "cli/droplingo.exe", "README.md", *extra):
                bundle.writestr(name, b"example")
            for name, data in (self.licenses if licenses is None else licenses).items():
                bundle.writestr(name, data)
        digest = sha256(self.archive.read_bytes()).hexdigest()
        self.checksum.write_bytes(f"{digest}  {NAME}\n".encode())

    def test_versions_use_exact_cli_and_config_including_the_rc_number(self):
        for version in ("0.9.0", "1.0.0", VERSION):
            self.assertEqual(package.release_name(f"DropLingo {version}", version),
                             f"DropLingo-{version}-windows-x64.zip")
        for version in ("1.0.0-rc", "1.0.0-rc.01", "1.0.0-rc.1/secret", "01.0.0"):
            with self.subTest(version=version), self.assertRaises(ValueError):
                package.release_name(f"DropLingo {version}", version)
        with self.assertRaises(ValueError):
            package.release_name("DropLingo 1.0.0", VERSION)

    def test_missing_or_invalid_sidecar_blocks_extraction(self):
        self.sample()
        valid = self.checksum.read_bytes()
        for data in (None, b"0" * 64 + valid[64:], valid.replace(b"-rc.1", b"-rc.2"), valid + valid):
            if data is None:
                self.checksum.unlink()
            else:
                self.checksum.write_bytes(data)
            with self.subTest(data=data), patch.object(ZipFile, "extractall", side_effect=AssertionError):
                with self.assertRaisesRegex(ValueError, "SHA-256"):
                    check(self.archive)

    def test_only_named_files_and_checked_licenses_pass_preflight(self):
        allowed = {"DropLingo.exe", "cli/droplingo.exe", "README.md", *self.licenses}
        link = ZipInfo("DropLingo.exe")
        link.external_attr = 0o120777 << 16
        with patch.object(package, "verify_notices") as notices:
            self.sample()
            with ZipFile(self.archive) as bundle:
                package.verify_inventory(bundle, allowed)
                notices.assert_called_once_with(bundle)
            for extra in ("../escape", "C:/keys", r"cli\droplingo.exe", "CLI/DROPLINGO.EXE",
                          "worker/settings.json", "tests/saves/file.save", "cli/droplingo.exe"):
                self.sample([extra])
                with self.subTest(extra=extra), ZipFile(self.archive) as bundle, self.assertRaises(ValueError):
                    package.verify_inventory(bundle, allowed)
            self.sample()
            with ZipFile(self.archive) as bundle, self.assertRaises(ValueError):
                package.verify_inventory(bundle, allowed | {"missing.dll"})
            self.sample(desktop=link)
            with ZipFile(self.archive) as bundle, self.assertRaises(ValueError):
                package.verify_inventory(bundle, allowed)

    def test_release_inputs_include_the_project_license_and_patch_permission(self):
        with patch.object(package, "replay_files", return_value=[]):
            inputs = package.sources()
        for name in self.licenses:
            self.assertEqual(inputs.get(name), package.ROOT / name)

    def test_project_license_and_patch_permission_must_match_before_extraction(self):
        sources = {name: None for name in ("DropLingo.exe", "cli/droplingo.exe", *self.licenses)}
        with patch.object(package, "configured_version", return_value=VERSION), \
                patch.object(package, "sources", return_value=sources), \
                patch.object(package, "verify_notices"), patch.object(package, "check_x64"), \
                patch.object(ZipFile, "extractall", side_effect=AssertionError):
            for name in self.licenses:
                for data in (None, self.licenses[name].replace(b"\n", b"\r\n")):
                    altered = self.licenses.copy()
                    if data is None:
                        del altered[name]
                    else:
                        altered[name] = data
                    self.sample(licenses=altered)
                    with self.subTest(name=name, data=data), self.assertRaisesRegex(ValueError, name):
                        check(self.archive)

    def test_wrong_release_name_blocks_extraction_even_with_matching_checksum(self):
        self.sample()
        with patch.object(package, "configured_version", return_value="1.0.0"), \
                patch.object(ZipFile, "extractall", side_effect=AssertionError):
            with self.assertRaisesRegex(ValueError, "version"):
                check(self.archive)

    def test_inventory_failure_never_reaches_extractall(self):
        self.sample(["worker/.env"])
        with patch.object(package, "configured_version", return_value=VERSION), \
                patch.object(package, "sources", return_value={"DropLingo.exe": None, "cli/droplingo.exe": None}), \
                patch.object(ZipFile, "extractall", side_effect=AssertionError):
            with self.assertRaisesRegex(ValueError, "inventory"):
                check(self.archive)


if __name__ == "__main__":
    unittest.main()
