"""Choose a generated fixture in the Windows dialog owned by the tested app."""
import ctypes as c
from ctypes import wintypes as w
from pathlib import Path
import sys
import time

ui = c.WinDLL("user32", use_last_error=True)
callback = c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
ui.GetWindowThreadProcessId.argtypes = [w.HWND, c.POINTER(w.DWORD)]
ui.GetClassNameW.argtypes = [w.HWND, w.LPWSTR, c.c_int]
ui.IsWindowVisible.argtypes = [w.HWND]
ui.EnumChildWindows.argtypes = [w.HWND, callback, w.LPARAM]
ui.GetDlgCtrlID.argtypes = [w.HWND]
ui.GetParent.argtypes = [w.HWND]
ui.GetParent.restype = w.HWND
ui.SendMessageW.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM]
ui.PostMessageW.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM]


def controls(parent, name):
    found = []

    @callback
    def visit(handle, _):
        owner = w.DWORD()
        ui.GetWindowThreadProcessId(handle, c.byref(owner))
        if owner.value == pid and ui.IsWindowVisible(handle):
            cls = c.create_unicode_buffer(64)
            ui.GetClassNameW(handle, cls, 64)
            if cls.value == name:
                found.append(handle)
        return True

    ui.EnumChildWindows(parent, visit, 0)
    return found


pid = int(sys.argv[1])
saving = sys.argv[3:] == ["--save"]
path = Path(sys.argv[2]).resolve(strict=not saving)
if saving and (path.suffix not in (".dlpatch", ".zip") or path.exists() or not path.parent.is_dir()):
    raise ValueError("An export must use a new local test filename")
if not path.is_relative_to(Path(__file__).resolve().parents[1] / "target"):
    raise ValueError("Only isolated test fixtures can be selected")
for _ in range(100):
    for dialog in controls(None, "#32770"):
        for edit in controls(dialog, "Edit"):
            # File-name combo and the folder dialog's standalone path input.
            if ui.GetDlgCtrlID(edit) not in (1001, 1152) and ui.GetDlgCtrlID(ui.GetParent(edit)) != 1148:
                continue
            time.sleep(.6)  # The Shell initializes this field asynchronously.
            value = c.create_unicode_buffer(str(path))
            if not ui.SendMessageW(edit, 0x000C, 0, c.addressof(value)):  # WM_SETTEXT
                continue
            time.sleep(.15)
            ok = next(h for h in controls(dialog, "Button") if ui.GetDlgCtrlID(h) == 1)
            ui.PostMessageW(ok, 0x00F5, 0, 0)  # BM_CLICK on the dialog's default button
            # Selecting a folder may first navigate inside the typed path.
            if path.is_dir():
                time.sleep(.65)
                if dialog in controls(None, "#32770"):
                    ui.PostMessageW(ok, 0x00F5, 0, 0)
                time.sleep(.6)
                if dialog in controls(None, "#32770"):
                    raise RuntimeError("Folder picker did not accept fixture")
            sys.exit(0)
    time.sleep(.08)
raise RuntimeError("No native picker found for the tested process")
