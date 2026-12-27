"""Archive one committed DropLingo release tree. Requires only Git and Python 3.10+."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import stat
import subprocess
import tempfile
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parents[1]
DESKTOP = "apps/desktop/"
TAURI = DESKTOP + "src-tauri/"
LICENSES = {
    "LICENSE": "8ceb4b9ee5adedde47b31e975c1d90c73ad27b6b165a1dcd80c7c545eb65b903",
    "PATCH-EXCEPTION.txt": "862e68e55e331419d984061c2f8a51fe3459eeab935d77df0cea560e310a406b",
}
BLOCKED = {
    ".git", ".tools", ".ssh", ".npmrc", "credentials", "credentials.json", "settings.json",
    "node_modules", "dist", "target", "__pycache__", "private", "workspaces", "saves", "cache",
    "zz_droplingo.rpy", "droplingo_fonts",
}
EXTENSIONS = re.compile(
    r"\.(?:zip|7z|rar|tar|gz|rpa|rpyc|dlpatch|apk|exe|msi|dll|pdb|pyc|save|log|pem|pfx|key|"
    r"(?:db|sqlite3?)(?:-shm|-wal|-journal)?)$"
)
SENSITIVE = re.compile(
    rb"chatgpt-(?:conversation|file)://|chatgpt\.com/(?:c|share)/|@user\.noreply\.gitee\.com"
    rb"|[a-z]:[\\/]users[\\/]|[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}"
    rb"|\b(?:sk-|gh[oprsu]_|github_pat_)[\w-]{16,}|-----BEGIN [A-Z ]{0,20}PRIVATE KEY-----"
    rb"|(?:api[_-]?key|access[_-]?token)['\"]?\s*[:=]\s*(?:['\"][\w./+-]{12,}|[\w./+-]{16,}(?=\s|$))"
    rb"|authorization['\"]?\s*[:=]\s*['\"]?bearer\s+[\w./+-]{20,}", re.I,
)


def git(*args):
    return subprocess.check_output(["git", "--no-replace-objects", *args], cwd=ROOT)


def inventory(commit):
    if not re.fullmatch("[a-f0-9]{40}", commit) or git("cat-file", "-t", commit) != b"commit\n":
        raise ValueError("Expected the full SHA of a commit")
    files = {}
    paths = {}
    for row in git("ls-tree", "-rz", commit).split(b"\0")[:-1]:
        header, raw = row.split(b"\t", 1)
        mode, kind, oid = header.split()
        if kind != b"blob" or mode not in (b"100644", b"100755"):
            raise ValueError("Unsupported source mode")
        name = raw.decode("utf-8")
        for part in name.casefold().split("/"):
            if (not part or part in BLOCKED or part.startswith(".env") or part.endswith((" ", "."))
                    or re.search(r'[<>:"\\|?*\x00-\x1f]', part)
                    or re.fullmatch(r"(?:con|prn|aux|nul|com[1-9]|lpt[1-9])(?:\..*)?", part)):
                raise ValueError("Unsafe source path")
        key = name.casefold()
        if (EXTENSIONS.search(key) or (key.endswith(".rpy") and not key.startswith(("tests/", "scripts/replay/")))
                or key.startswith("apps/desktop/src-tauri/gen/")):
            raise ValueError("Private or generated path")
        # Reject paths that collapse to the same file or directory on Windows.
        for path in (*Path(name).parents, Path(name)):
            value = path.as_posix()
            if paths.setdefault(value.casefold(), value) != value:
                raise ValueError("Ambiguous source path")
        files[name] = oid
    return files


def verify_snapshot(bundle, prefix, commit, files):
    if bundle.comment != commit.encode():
        raise ValueError("Archive commit does not match")
    expected = {prefix + p for p in files}
    directories = {d.as_posix() + "/" for p in expected for d in Path(p).parents if d != Path(".")}
    seen = set()
    for item in bundle.infolist():
        name = item.filename
        if (item.orig_filename != name or name in seen or stat.S_ISLNK(item.external_attr >> 16)
                or name not in (directories if item.is_dir() else expected)):
            raise ValueError("Unexpected source inventory member")
        seen.add(name)
        if item.is_dir():
            continue
        path = name[len(prefix):]
        data = bundle.read(item)
        # Compare with the Git blob, allowing only text checkout line endings.
        def matches(body):
            framed = b"blob %d\0" % len(body) + body
            return hashlib.sha1(framed).hexdigest().encode() == files[path]

        if not matches(data) and (b"\0" in data or not matches(data.replace(b"\r\n", b"\n"))):
            raise ValueError(f"Source content differs from commit: {path}")
        # This public illustration carries C2PA manifest, instance and certificate
        # UUIDs. Preserve the signed provenance only for this reviewed Git asset.
        reviewed_art = (path == DESKTOP + "src/cafe.png" and hashlib.sha256(data).hexdigest()
                        == "e206e5dbacc6da1ce678a86156b31e10ddaa208caef99458d9dd3327aa5a0e48")
        if SENSITIVE.search(data) and not reviewed_art:
            raise ValueError(f"Review sensitive content in {path}")
        if b"\0" in data and not path.endswith((".png", ".ico", ".otf")):
            raise ValueError(f"Unexpected binary content in {path}")
    if not expected <= seen:
        raise ValueError("Incomplete source inventory")


def verify_metadata(bundle, prefix, version):
    def read(name):
        return bundle.read(prefix + name).replace(b"\r\n", b"\n")

    for name, digest in LICENSES.items():
        if hashlib.sha256(read(name)).hexdigest() != digest:
            raise ValueError(f"Review changed license: {name}")
    package = json.loads(read(DESKTOP + "package.json"))
    lock = json.loads(read(DESKTOP + "package-lock.json"))
    npm_root = lock["packages"][""]
    if any(p["version"] != version for p in (package, lock, npm_root)):
        raise ValueError("npm version mismatch")
    if package.get("license") != "GPL-3.0-only":
        raise ValueError("Review npm license")
    if any(package.get(k) != npm_root.get(k) for k in ("name", "license", "dependencies", "devDependencies")):
        raise ValueError("npm lockfile mismatch")
    # Check the pinned workspace format without a third-party TOML parser on Python 3.10.
    members = {"apps/cli": "droplingo", "crates/core": "droplingo-core",
               "crates/desktop": "droplingo-desktop", "crates/model": "droplingo-model"}
    for member, name in members.items():
        manifest = read(member + "/Cargo.toml").decode()
        if f'name = "{name}"' not in manifest or "version.workspace = true" not in manifest:
            raise ValueError(f"Review version inheritance in {member}")
    for base, table, binary in (("", "workspace.package", "droplingo"), (TAURI, "package", "droplingo-app")):
        manifest = read(base + "Cargo.toml").decode().split(f"[{table}]", 1)[-1].split("\n[", 1)[0]
        if f'version = "{version}"' not in manifest or 'license = "GPL-3.0-only"' not in manifest:
            raise ValueError(f"Cargo version or license mismatch: {base}Cargo.toml")
        locked = re.findall(r'^name = "(droplingo[^"]*)"\nversion = "([^"]+)"',
                            read(base + "Cargo.lock").decode(), re.M)
        required = (set(members.values()) - {"droplingo"}) | {binary}
        if sorted(locked) != sorted((name, version) for name in required):
            raise ValueError(f"Cargo version mismatch: {base}Cargo.lock")


def build(commit, output):
    files = inventory(commit)
    version = json.loads(git("show", f"{commit}:{TAURI}tauri.conf.json"))["version"]
    if not re.fullmatch(r"(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}", version):
        raise ValueError("Expected a stable version")
    prefix = f"DropLingo-{version}/"
    name = f"DropLingo-{version}-source.zip"
    output.mkdir(exist_ok=True, parents=True)
    with tempfile.TemporaryDirectory(dir=output) as temp:
        archive = Path(temp) / name
        git("archive", "--format=zip", "--prefix=" + prefix, "--output=" + str(archive), commit)
        with ZipFile(archive) as bundle:
            verify_snapshot(bundle, prefix, commit, files)
            verify_metadata(bundle, prefix, version)
        digest = hashlib.sha256(archive.read_bytes()).hexdigest()
        checksum = Path(temp) / (name + ".sha256")
        checksum.write_bytes(f"{digest}  {name}\n".encode())
        archive.replace(output / name)
        checksum.replace(output / checksum.name)
    print(f"{name}  commit {commit}  SHA-256 {digest}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    try:
        build(args.commit, args.output.resolve())
    except (ValueError, KeyError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"Source release failed: {error}\n")
