"""Use the Windows Save As type list and Ctrl+S on a new project."""
import ctypes as C
import os
from pathlib import Path
import sys
import time

from bae_window import U, W, NEW_COMP, click, until, write
from panels_remember import ready
from press_keys import press
from release_window import title


def combo(dialog):
    found = []
    def child(w, data):
        name = C.create_unicode_buffer(100)
        U.GetClassNameW(w, name, 100)
        if U.IsWindowVisible(w) and name.value == "ComboBox":
            count = U.SendMessageW(w, 0x146, 0, 0)
            if count in (3, 4):
                found.append((w, count))
        return True
    U.EnumChildWindows(dialog, C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)(child), 0)
    return found[0] if found else None


def verify(exe, out, new):
    out.mkdir(exist_ok=True, parents=True)
    file = out.resolve() / "Selected.aep"
    def format_id():
        data = file.read_bytes()
        start = data.index(b"head") + 8
        return data[start:start+4].hex()

    bae, d = ready(exe, str(out), comp=False)
    try:
        print(d.script(NEW_COMP)[:200])
        d.settle()
        press("Ctrl+Shift+S")
        dialog = until(bae.dialog, 12, "Save As")
        assert dialog
        bae.shot("dialog")
        box, count = until(lambda: combo(dialog), 8, "file type menu")
        r = W.RECT()
        U.GetWindowRect(box, C.byref(r))
        click(r.right - 10, (r.top + r.bottom) // 2)
        bae.shot("formats")
        print("Number of project file types", count, flush=True)
        if not new:
            assert count == 3
            return
        assert count == 4
        press("End Enter")
        time.sleep(.5)
        assert U.SendMessageW(box, 0x147, 0, 0) == 3
        press("Alt+N Ctrl+A")
        write(str(file))
        time.sleep(.5)
        bae.shot("selected")
        press("Enter")
        assert until(lambda: file.exists() and "25.x" in title(bae), 20, "saved as 25.x")
        bae.shot("saved-25")
        assert format_id() == "00600009", (title(bae), format_id())
        mtime = file.stat().st_mtime_ns
        d.script(NEW_COMP)
        d.settle()
        assert "*" in title(bae), title(bae)
        press("Ctrl+S")
        assert until(lambda: file.stat().st_mtime_ns != mtime and "*" not in title(bae), 20, "saved again")
        bae.shot("saved-again")
        assert format_id() == "00600009" and "25.x" in title(bae)
        print("Ctrl+S kept 25.x", title(bae), flush=True)
    finally:
        bae.shot("last")
        bae.process.kill()
        bae.process.wait(20)


if __name__ == "__main__":
    verify(os.path.abspath(sys.argv[1]), Path(sys.argv[2]) / "format", sys.argv[3] == "save")
