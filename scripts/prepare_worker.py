"""Assemble the isolated Windows x64 decoder. Offline unless --download is set."""
import argparse
from hashlib import sha256
from pathlib import Path
from urllib.request import urlopen
from zipfile import ZipFile, ZIP_DEFLATED

ROOT = Path(__file__).resolve().parents[1]
CACHE = ROOT / ".tools/v03"
PYTHON = "python-3.13.17-embed-amd64.zip"
UNRPYC = "unrpyc-2.0.4"
MODULES = ("python.exe", "python313.dll", "python313.zip", "vcruntime140.dll", "vcruntime140_1.dll")
FILES = MODULES + ("python313._pth", "decompiler.zip", "worker.py", "PYTHON-LICENSE.txt", "UNRPYC-LICENSE.txt")
RUNTIME = ROOT / "target/worker"


def checked(name, url, digest, download):
    path = CACHE / name
    if not path.exists() and download:
        if CACHE.resolve().drive.upper() != "D:":
            raise RuntimeError("Use D: for downloads")
        CACHE.mkdir(parents=True, exist_ok=True)
        with urlopen(url, timeout=120) as response:
            data = response.read(32 << 20)
        if sha256(data).hexdigest() != digest:
            raise ValueError(f"Unexpected download digest for {name}")
        path.write_bytes(data)
    if not path.is_file():
        raise FileNotFoundError(f"{path} missing. Run python scripts/prepare_worker.py --download")
    if sha256(path.read_bytes()).hexdigest() != digest:
        raise ValueError(f"Unexpected cache digest for {name}")
    return ZipFile(path)


def prepare(download=False):
    with checked(PYTHON, f"https://www.python.org/ftp/python/3.13.17/{PYTHON}",
                 "9e35319bffedab8b36ad44d8f377cb4f1733bcec257a0b6d04d94f01486ddb38", download) as py, \
         checked(UNRPYC + ".zip", "https://codeload.github.com/CensoredUsername/unrpyc/zip/refs/tags/v2.0.4",
                 "df7446d89f68a9a94a62378248da875e9e75e983bf81de53d92b2c19f359673e", download) as upstream:
        RUNTIME.mkdir(parents=True, exist_ok=True)
        for name in MODULES:
            (RUNTIME / name).write_bytes(py.read(name))
        (RUNTIME / "PYTHON-LICENSE.txt").write_bytes(py.read("LICENSE.txt"))
        (RUNTIME / "UNRPYC-LICENSE.txt").write_bytes(upstream.read(UNRPYC + "/LICENSE"))
        (RUNTIME / "python313._pth").write_bytes(b"python313.zip\ndecompiler.zip\n")
        with ZipFile(RUNTIME / "decompiler.zip", "w", ZIP_DEFLATED) as modules:
            for name in sorted(upstream.namelist()):
                if name.startswith(UNRPYC + "/decompiler/") and name.endswith(".py"):
                    modules.writestr(name.split("/", 1)[1], upstream.read(name))
        (RUNTIME / "worker.py").write_bytes((ROOT / "scripts/worker.py").read_bytes())
    for build in (ROOT / "target", ROOT / "apps/desktop/src-tauri/target"):
        for mode in ("debug", "release"):
            folder = build / mode / "worker"
            folder.mkdir(parents=True, exist_ok=True)
            for name in FILES:
                (folder / name).write_bytes((RUNTIME / name).read_bytes())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--download", action="store_true", help="download missing pinned archives to D:")
    prepare(parser.parse_args().download)
    print(f"{RUNTIME} prepared ({sum((RUNTIME / f).stat().st_size for f in FILES)} bytes)")
