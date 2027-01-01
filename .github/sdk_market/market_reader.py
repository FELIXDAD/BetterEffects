"""Read the focused panel without traversing unrelated windows behind it."""
import ctypes as C
import time
from market_desktop import U, note


def scoped_reader(ui):
    d = ui.d
    read = d.panels.read
    try:
        # Cached names and rectangles suffice. No UIA element actions are needed.
        d.panels.request.AutomationElementMode = 0
    except Exception as exc:
        note("uia-request", message=str(exc)[:100])
    def title(hwnd):
        value = C.create_unicode_buffer(256)
        U.GetWindowTextW(hwnd, value, len(value))
        return value.value
    def read_active():
        floating = d.floating()
        stamp = tuple((w, title(w)) for w in floating)
        menu = tuple(d.menus())
        if ui.last and ui.last[0] == (stamp,menu) and time.monotonic() - ui.last[1] < .85:
            return ui.last[2]
        before = time.monotonic()
        nodes = None
        if not menu:
            for w,label in stamp:
                import ctypes.wintypes as W
                rect = W.RECT()
                U.GetWindowRect(w, C.byref(rect))
                if rect.right - rect.left < 800:
                    continue
                try:
                    found = d.inside(w)
                except Exception:
                    continue
                if any(n[0] == "All Plug-ins" for n in found):
                    nodes = found
                    break
        if nodes is None:
            nodes = read()
        nodes = list(dict.fromkeys(nodes))
        done = time.monotonic()
        if done - before > .8:
            note("uia-seconds", seconds=round(done-before,2), windows=stamp, labels=len(nodes))
        ui.last = ((stamp,menu),done,nodes)
        return nodes
    ui.last = None
    d.panels.read = read_active
