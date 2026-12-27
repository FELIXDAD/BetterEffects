"""Preferences > Appearance > UI Text Size in BAE's real window (Windows).

    python tools/windows/text_size.py path/to/bae.exe out_folder [project.aep, not used]

At several scales of the display: the tools are as large as the scale times the text size says, and a
click lands where it is made. Then the size is changed in Preferences as a person does it: the window
follows at once, Cancel takes it back, OK keeps it. Last a window of 1280 x 720 with the largest size: OK
and Cancel of Preferences and of Composition Settings are inside it. Changes the scale of this computer's
display and puts it back; takes the keyboard and the pointer: only for a computer nobody uses.
"""

import ctypes as C
import json
import os
import sys
import time
from ctypes import wintypes as W

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from bae_window import U, Bae, Results, click, until  # noqa: E402
from change_scale import scale  # noqa: E402
from press_keys import Panels, press  # noqa: E402

SIZES = {"small": 0.9, "standard": 1.0, "large": 1.25, "extra_large": 1.5}
NAMES = {"small": "Small (90%)", "standard": "Standard (100%)", "large": "Large (125%)",
         "extra_large": "Extra Large (150%)"}
# A tool's button in the toolbar, in points at the standard size.
TOOL = 24
SCENE = 'var c = app.project.items.addComp("Sizes", 640, 360, 1, 5, 30); c.openInViewer(); c.name;'


class Sizes:
    def __init__(self, bae, results):
        self.bae, self.results = bae, results
        self.panels = Panels(bae.window)

    def find(self, name, seconds=60, last=False):
        """Where the thing called `name` is; the lowest of several with `last`."""
        def there():
            found = [r for r in self.panels.read() if r[0] == name and r[3] > r[1]]
            return sorted(found, key=lambda r: r[2])[-1 if last else 0][1:] if found else None

        return until(there, seconds, name)

    def press(self, name, last=False):
        r = self.find(name, last=last)
        if r:
            click((r[0] + r[2]) / 2, (r[1] + r[3]) / 2)
        return r

    def tool(self, wanted, seconds=60):
        """How wide the Hand tool's button is, once it is as wide as `wanted` says (or what it is then)."""
        width = lambda: (lambda r: r and r[2] - r[0])(self.find("Hand Tool", 10))
        near = lambda: (lambda w: w and abs(w - wanted) <= 1.01 and w)(width())
        return until(near, seconds, None) or width()

    def blue(self, r):
        """Whether the tool in `r` is the current one: its button is blue."""
        from PIL import ImageGrab

        red, green, blue = ImageGrab.grab().getpixel((int(r[0] + 4), int((r[1] + r[3]) / 2)))[:3]
        return blue > 150 and red < 110

    def look(self, per_cent, size):
        """The tools' size at this scale and text size, and whether a click lands on them."""
        wanted = TOOL * per_cent / 100 * SIZES[size]
        width = self.tool(wanted)
        self.results.add(bool(width) and abs(width - wanted) <= 1.01,
                         f"{per_cent} %, {size}: a tool is {width} pixels wide, {wanted:.1f} wanted")
        for tool in ("Hand Tool", "Selection Tool"):
            r = self.press(tool)
            hit = r and until(lambda: self.blue(r), 30, None)
            self.results.add(bool(hit), f"{per_cent} %, {size}: a click on the {tool} takes it")
        self.bae.shot(f"{per_cent}_{size}")

    def preferences(self, page="Appearance"):
        press("Ctrl+Alt+;")
        self.press(page, last=False)

    def choose(self, before, size):
        self.press(NAMES[before])
        self.press(NAMES[size], last=True)

    def inside(self, what):
        """Whether OK and Cancel of the open dialog are in the window."""
        r, corner = W.RECT(), W.POINT(0, 0)
        U.GetClientRect(W.HWND(self.bae.window), C.byref(r))
        U.ClientToScreen(W.HWND(self.bae.window), C.byref(corner))
        for name in ("OK", "Cancel"):
            at = self.find(name)
            good = at and corner.x <= at[0] and corner.y <= at[1] and at[2] <= corner.x + r.right and at[3] <= corner.y + r.bottom
            self.results.add(bool(good), f"{what}: {name} is at {at}, the window {r.right} x {r.bottom} from {corner.x}, {corner.y}")

    def kept(self):
        with open(os.path.join(self.bae.home, "config", "preferences.json"), encoding="utf-8") as file:
            return json.load(file)["data"].get("appearance.ui_text_size")


def main():
    exe, out = os.path.abspath(sys.argv[1]), sys.argv[2]
    os.makedirs(out, exist_ok=True)
    before, results = scale(), Results()
    print("scale before:", before, flush=True)
    bae = None
    try:
        scale(125)
        time.sleep(3)
        bae = Bae(exe, out, {"appearance.language": "en", "appearance.ui_text_size": "large",
                             "startup_repair.enable_home_screen": False})
        until(bae.endpoint, 60, "endpoint")
        bae.prepared()
        bae.front()
        desk = Sizes(bae, results)
        for per_cent in (125, 150, 100):
            scale(per_cent)
            dpi = lambda: U.GetDpiForWindow(W.HWND(bae.window)) == per_cent * 96 // 100
            until(dpi, 30, f"window at {per_cent} %")
            time.sleep(4)
            bae.front()
            desk.look(per_cent, "large")

        # In Preferences: at once, back with Cancel, kept with OK.
        desk.preferences()
        desk.choose("large", "extra_large")
        width = desk.tool(TOOL * 1.5)
        results.add(width is not None and abs(width - 36) <= 1.01, f"chosen in Preferences: a tool is {width} pixels wide at once, 36 wanted")
        bae.shot("chosen")
        desk.inside("Preferences, Extra Large")
        desk.press("Cancel")
        width = desk.tool(TOOL * 1.25)
        results.add(width is not None and abs(width - 30) <= 1.01, f"Cancel: {width} pixels again, 30 wanted")
        results.add(desk.kept() == "large", f"after Cancel the file says {desk.kept()}")
        desk.preferences()
        desk.choose("large", "extra_large")
        desk.press("OK")
        results.add(bool(until(lambda: desk.kept() == "extra_large", 20, None)), f"after OK the file says {desk.kept()}")
        desk.look(100, "extra_large")

        # A small window.
        U.ShowWindow(W.HWND(bae.window), 9)
        U.SetWindowPos(W.HWND(bae.window), None, 60, 40, 1296, 760, 0x0004)
        time.sleep(4)
        desk.preferences()
        desk.inside("Preferences in a small window")
        bae.shot("small_preferences")
        desk.press("Cancel")
        print("comp:", bae.tool("script_run", source=SCENE)[:200])
        time.sleep(4)
        press("Ctrl+K")
        desk.inside("Composition Settings in a small window")
        bae.shot("small_composition_settings")
        desk.press("Cancel")
        # And back to what it was, which has to work in any window.
        desk.preferences()
        desk.choose("extra_large", "standard")
        desk.press("OK")
        width = desk.tool(TOOL)
        results.add(width == TOOL, f"back to Standard: a tool is {width} pixels wide, {TOOL} wanted")
        bae.shot("standard_again")
    finally:
        scale(before)
    results.end(bae)


if __name__ == "__main__":
    main()
