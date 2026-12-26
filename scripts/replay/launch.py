"""This script is entered only through the suspended AppContainer child."""
import ctypes
from ctypes import wintypes
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile


def isolation(root):
    token = wintypes.HANDLE()
    if not ctypes.windll.advapi32.OpenProcessToken(wintypes.HANDLE(-1), 8, ctypes.byref(token)):
        raise RuntimeError("No token")
    try:
        for info, expected in ((29, 1), (30, 0)):  # AppContainer, no capabilities.
            out = ctypes.create_string_buffer(8192)
            count = wintypes.DWORD()
            if not ctypes.windll.advapi32.GetTokenInformation(
                token, info, out, len(out), ctypes.byref(count)
            ) or int.from_bytes(out.raw[:4], "little") != expected:
                raise RuntimeError("No isolation")
    finally:
        ctypes.windll.kernel32.CloseHandle(token)
    try:
        (root / "unexpected-write").write_bytes(b"")
    except PermissionError:
        pass
    else:
        raise RuntimeError("Unsafe runtime ACL")
    try:
        subprocess.run([sys.executable, "-I", "-c", "pass"])
    except OSError:
        pass
    else:
        raise RuntimeError("No process limit")


root = Path(__file__).resolve().parent
scratch = root / "scratch"
project = scratch / "project"
isolation(root)
for name in ("APPDATA", "LOCALAPPDATA", "USERPROFILE", "HOME", "TEMP", "TMP", "TMPDIR", "RENPY_PATH_TO_SAVES"):
    path = scratch / name
    path.mkdir()
    os.environ[name] = str(path)
tempfile.tempdir = os.environ["TEMP"]
os.environ.update(
    SDL_VIDEODRIVER="dummy", SDL_VIDEO_DRIVER="dummy", SDL_AUDIODRIVER="dummy",
    RENPY_DISABLE_SOUND="1", RENPY_TEST_READONLY_COMMON="1",
    RENPY_DISABLE_BACKUPS="I take responsibility for this.",
    PYTHONDONTWRITEBYTECODE="1", PYTHONNOUSERSITE="1",
)
(scratch / "saves").mkdir()
print("DLP1 guard", flush=True)
os.chdir(project)
sys.argv = [str(root / "sdk/renpy.py"), str(project), "test", "--nopersist",
            "--report-detailed", "--savedir", str(scratch / "saves")]
runpy.run_path(sys.argv[0], run_name="__main__")

