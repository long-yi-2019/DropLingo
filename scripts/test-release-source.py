"""Run the source archive CLI against disposable local repositories."""
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parents[1]
DESKTOP = "apps/desktop/"
TAURI = DESKTOP + "src-tauri/"
VERSION = json.loads((ROOT / DESKTOP / "package.json").read_bytes())["version"]
NAME = f"DropLingo-{VERSION}-source.zip"
PREFIX = f"DropLingo-{VERSION}/"


class SourceRelease(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.sandbox = tempfile.TemporaryDirectory()
        cls.addClassCleanup(cls.sandbox.cleanup)
        cls.repo = Path(cls.sandbox.name) / "源码 仓库"
        cls.repo.mkdir()
        cls.git("init", "-q")
        cls.git("config", "user.name", "Fixture")
        cls.git("config", "user.email", "fixture@example.invalid")
        for name in (
            "LICENSE", "PATCH-EXCEPTION.txt", "Cargo.toml", "Cargo.lock",
            DESKTOP + "package.json", DESKTOP + "package-lock.json",
            TAURI + "Cargo.toml", TAURI + "Cargo.lock", TAURI + "tauri.conf.json",
            "apps/cli/Cargo.toml", "crates/model/src/lib.rs", "crates/core/Cargo.toml", "crates/desktop/Cargo.toml",
            "crates/model/Cargo.toml", "scripts/package.py", "scripts/dev-env.ps1",
            "docs/development.md", "tests/games/hello/game/script.rpy",
        ):
            path = cls.repo / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes((ROOT / name).read_bytes())
        (cls.repo / ".gitattributes").write_bytes(b"*.cmd text eol=crlf\n")
        (cls.repo / "run.cmd").write_bytes(b"echo sample\r\n")
        cls.git("add", "-f", ".")
        cls.git("commit", "-qm", "initial")
        cls.commit = cls.git("rev-parse", "HEAD")
        # The script, a local configuration and a newer guide are outside the commit.
        tool = Path(__file__).with_name("release_source.py")
        if tool.exists():
            (cls.repo / "scripts/release_source.py").write_bytes(tool.read_bytes())
        (cls.repo / ".env").write_text("private", encoding="utf-8")
        (cls.repo / "docs/development.md").write_text("local edit", encoding="utf-8")

    @classmethod
    def git(cls, *args, data=None):
        return subprocess.check_output(
            ["git", "-c", "core.autocrlf=false", "-c", "commit.gpgsign=false", *args],
            cwd=cls.repo, input=data,
        ).decode().strip()

    def variant(self, name, data, mode="100644"):
        self.git("read-tree", self.commit)
        if data is None:
            self.git("update-index", "--force-remove", "--", name)
        else:
            oid = self.git("hash-object", "-w", "--stdin", data=data)
            self.git("update-index", "--add", "--cacheinfo", mode, oid, name)
        return self.git("commit-tree", self.git("write-tree"), "-m", "fixture")

    def run_cli(self, commit):
        return subprocess.run(
            [sys.executable, "-B", "-X", "utf8", "scripts/release_source.py",
             "--commit", commit, "--output", self._testMethodName],
            cwd=self.repo, capture_output=True, encoding="utf-8",
        )

    def test_complete_committed_snapshot_excludes_local_files_and_preserves_crlf(self):
        result = self.run_cli(self.commit)
        self.assertEqual(result.returncode, 0, result.stderr)
        folder = self.repo / self._testMethodName
        path = folder / NAME
        self.assertEqual((folder / (NAME + ".sha256")).read_bytes(),
                         f"{sha256(path.read_bytes()).hexdigest()}  {NAME}\n".encode())
        with ZipFile(path) as bundle:
            self.assertEqual(bundle.comment, self.commit.encode())
            actual = {e.filename for e in bundle.infolist() if not e.is_dir()}
            tracked = self.git("ls-tree", "-r", "--name-only", self.commit).splitlines()
            self.assertEqual(actual, {PREFIX + p for p in tracked})
            self.assertEqual(bundle.read(PREFIX + "run.cmd"), b"echo sample\r\n")
            self.assertEqual(bundle.read(PREFIX + "docs/development.md").replace(b"\r\n", b"\n"),
                             (ROOT / "docs/development.md").read_bytes().replace(b"\r\n", b"\n"))

    def rejected(self, commit, reason):
        result = self.run_cli(commit)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(reason, result.stderr)
        self.assertNotIn("X" * 25, result.stderr)
        folder = self.repo / self._testMethodName
        self.assertFalse(list(folder.glob("*.zip*")))

    def test_preserves_reviewed_cafe_provenance(self):
        name = DESKTOP + "src/cafe.png"
        art = (ROOT / name).read_bytes()
        result = self.run_cli(self.variant(name, art))
        self.assertEqual(result.returncode, 0, result.stderr)
        with ZipFile(self.repo / self._testMethodName / NAME) as z:
            self.assertEqual(z.read(PREFIX + name), art)

    def test_provenance_approval_is_bound_to_exact_bytes_and_path(self):
        name = DESKTOP + "src/cafe.png"
        art = (ROOT / name).read_bytes()
        self.rejected(self.variant(name, art + b"changed"), "sensitive")
        self.rejected(self.variant("elsewhere.png", art), "sensitive")

    def test_rejects_symbolic_revisions_and_non_commit_objects(self):
        for revision in ("HEAD", self.commit[:9], self.git("rev-parse", "HEAD^{tree}")):
            with self.subTest(revision=revision):
                self.rejected(revision, "commit")

    def test_rejects_unsafe_or_private_paths_and_links(self):
        for name in ("Docs/sample.md", "docs/Development.md", ".env.local",
                     "settings.json", "workspaces/run.db", "game/pack.rpa", "game/script.rpy",
                     "target/output", "apps/desktop/dist/index.html", "games.zip"):
            with self.subTest(name=name):
                self.rejected(self.variant(name, b"local"), "path")
        self.rejected(self.variant("link", b"../private", "120000"), "mode")

    def test_rejects_private_content_without_printing_the_secret(self):
        for marker in (b"chatgpt-" + b"conversation://private", b"apiKey: '" + b"a" * 32 + b"'",
                       b"sk" + b"-" + b"X" * 25, b"@user." + b"noreply.gitee.com"):
            with self.subTest(marker=marker):
                commit = self.variant("docs/notes.md", marker)
                self.rejected(commit, "sensitive")

    def test_requires_both_licenses_and_agreeing_versions_and_locks(self):
        for name in ("LICENSE", "PATCH-EXCEPTION.txt"):
            with self.subTest(name=name):
                self.rejected(self.variant(name, b"changed"), "license")
        for name in ("Cargo.lock", TAURI + "Cargo.lock", DESKTOP + "package-lock.json"):
            with self.subTest(name=name):
                self.rejected(self.variant(name, None), name)
        changed = (self.repo / "Cargo.lock").read_bytes().replace(
            b'version = "' + VERSION.encode() + b'"', b'version = "0.0.0"')
        self.rejected(self.variant("Cargo.lock", changed), "version")
        self.rejected(self.variant(DESKTOP + "package.json", b'{"version":"0.0.0"}'), "version")

    def test_rejects_git_attribute_exclusions_and_substitutions(self):
        self.rejected(self.variant(".gitattributes", b"docs export-ignore\n"), "inventory")
        index = self.variant(".gitattributes", b"docs/development.md export-subst\n")
        oid = self.git("hash-object", "-w", "--stdin", data=b"$Format:%H$")
        self.git("update-index", "--add", "--cacheinfo", "100644", oid, "docs/development.md")
        self.rejected(self.git("commit-tree", self.git("write-tree"), "-p", index, "-m", "fixture"),
                      "content")


if __name__ == "__main__":
    unittest.main()
