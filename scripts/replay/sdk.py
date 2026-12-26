"""Distributable subset of the pinned Windows SDK. Never run it on the host."""
from hashlib import sha256
from pathlib import Path

PIN = Path(__file__).with_name("sdk.sha256").read_text("ascii").strip()
WIN = "lib/py3-windows-x86_64"


def files(sdk: Path) -> list[str]:
    names = ["LICENSE.txt", "renpy.py"]
    for directory in ("renpy", "lib/python3.12", WIN):
        for path in (sdk / directory).rglob("*"):
            if path.is_file() and "__pycache__" not in path.parts:
                # Keep this subset in sync with the Windows sandbox staging filter.
                if directory == WIN and (path.name.lower() == "d3dcompiler_47.dll" or
                                         (path.suffix not in (".dll", ".txt") and path.name != "python.exe")):
                    continue
                names.append(path.relative_to(sdk).as_posix())
    digest = sha256()
    names.sort()
    for name in names:
        digest.update(name.encode("utf-8") + b"\0")
        digest.update(sha256((sdk / name).read_bytes()).digest())
    if digest.hexdigest() != PIN:
        raise ValueError("Unexpected Ren'Py SDK revision: " + digest.hexdigest())
    return names

