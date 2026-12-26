"""Check the native failure path without uninstalling the machine's WebView2."""
import ctypes as c
from ctypes import wintypes as w
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
ui = c.WinDLL("user32", use_last_error=True)
callback = c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
ui.GetWindowThreadProcessId.argtypes = [w.HWND, c.POINTER(w.DWORD)]
ui.GetWindowTextW.argtypes = [w.HWND, w.LPWSTR, c.c_int]
ui.IsWindowVisible.argtypes = [w.HWND]
ui.PostMessageW.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM]


def check(exe):
    with tempfile.TemporaryDirectory(dir=ROOT / "target", prefix="启动 测试 ") as folder:
        root = Path(folder)
        empty = root / "empty"
        empty.mkdir()
        env = {k: v for k, v in os.environ.items() if not k.startswith(("DROPLINGO_", "WEBVIEW2_"))}
        env.update(LOCALAPPDATA=folder, WEBVIEW2_USER_DATA_FOLDER=str(root / "profile"),
                   WEBVIEW2_BROWSER_EXECUTABLE_FOLDER=str(empty))
        proc = subprocess.Popen([exe], cwd=exe.parent, env=env)
        titles = set()

        @callback
        def inspect(hwnd, _):
            pid = w.DWORD()
            ui.GetWindowThreadProcessId(hwnd, c.byref(pid))
            if pid.value == proc.pid and ui.IsWindowVisible(hwnd):
                title = c.create_unicode_buffer(256)
                ui.GetWindowTextW(hwnd, title, len(title))
                titles.add(title.value)
                if "WebView2" in title.value:
                    ui.PostMessageW(hwnd, 0x10, 0, 0)  # WM_CLOSE, only our own test dialog
            return True

        try:
            deadline = time.monotonic() + 15
            while proc.poll() is None and time.monotonic() < deadline:
                ui.EnumWindows(inspect, 0)
                time.sleep(0.1)
            if not any("WebView2" in title for title in titles):
                raise AssertionError(f"No native WebView2 guidance, exit={proc.poll()}, titles={titles}")
            if proc.poll() != 1:
                raise AssertionError("Expected a clean failure after dismissing the native prompt")
            print("PASS WebView2 unavailable / native guidance and exit")
        finally:
            if proc.poll() is None:
                proc.terminate()
                proc.wait(timeout=10)


if __name__ == "__main__":
    check(Path(sys.argv[1]).resolve(strict=True))
