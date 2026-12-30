"""Check both disabled menu tips and open the system sound page on an idle Windows runner."""

import ctypes as C
import os
import sys
import time
import traceback

from bae_window import Bae, Results, U, until
from use_mouse import Mouse, press


def check_tip(d, parent):
    d.menu(*parent)
    labels = [n for menu in d.menus() for n in d.inside(menu)]
    row = next(n for n in labels if "Adobe Media Encoder" in n[0])
    _, left, top, right, bottom = row
    if len(parent) > 1:
        d.hand.go((left + 20, d.hand.at[1]))
    d.hand.go(((left + right) / 2, (top + bottom) / 2))
    time.sleep(2)
    d.bae.shot(parent[0] + "-tip")
    tip = U.FindWindowExW(None, None, "tooltips_class32", None)
    titles = []
    while tip:
        if U.IsWindowVisible(tip):
            name = C.create_unicode_buffer(512)
            U.GetWindowTextW(tip, name, 512)
            titles.append(name.value)
        tip = U.FindWindowExW(None, tip, "tooltips_class32", None)
    print("visible native tips", titles, flush=True)
    assert titles, "no native tooltip"


def main():
    exe, out = map(os.path.abspath, sys.argv[1:3])
    os.makedirs(out, exist_ok=True)
    os.environ["BAE_LANG"] = "en"
    bae = Bae(exe, out, {"startup_repair.enable_home_screen": False, "previews.cache_frames_when_idle": False})
    results = Results()
    until(bae.endpoint, 60, "endpoint")
    bae.prepared()
    bae.front()
    from PIL import Image
    picture = os.path.join(out, "picture.png")
    Image.new("RGB", (120, 90), (255, 140, 0)).save(picture)
    d = Mouse(bae, picture)
    d.scene()
    until(lambda: d.rects("“Blue” · Duration Bar$"), 30, "the project in the Timeline")
    d.pace()
    for path in [("Composition",), ("File", "Export")]:
        try:
            check_tip(d, path)
            results.add(True, str(path))
        except Exception as error:
            traceback.print_exc()
            bae.shot("missing-" + path[0])
            results.add(False, str(error))
        for _ in path:
            press("Esc")
        d.settle()
    try:
        d.menu("Edit", "Preferences", "Audio")
        d.settle()
        bae.shot("audio")
        d.hand.click(d.middle("^Settings(…|[.]{3})$"))
        def visible():
            window = U.GetForegroundWindow()
            if not window or window == bae.window:
                return None
            return [n[0] for n in d.inside(window) if "Sound" in n[0] or "Output" in n[0]]
        page = until(visible, 28, None)
        time.sleep(1)
        bae.shot("system-sound")
        print("Sound page", page, flush=True)
        results.add(bool(page), "system sound page")
    except Exception as error:
        traceback.print_exc()
        bae.shot("sound-failed")
        results.add(False, str(error))
    results.end(bae)


if __name__ == "__main__":
    main()
