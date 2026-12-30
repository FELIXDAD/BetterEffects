"""Check both disabled menu tips and check label and mode controls on an idle Windows runner."""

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
        from guides_and_axes import result
        read = "var v = -1; for(var i=1;i<=app.project.numItems;i++) {var a=app.project.item(i); if(a.name==='Picture')v=a.label;} v"
        old = int(result(d, read))
        d.hand.click(d.middle("^Picture · Label$"))
        d.settle()
        bae.shot("project-label")
        assert d.rects("^Select Label Group$")
        d.hand.click(d.middle("^Yellow$" if old != 2 else "^Red$"))
        d.settle()
        bae.shot("project-new-label")
        new = int(result(d, read))
        print("label",old,new,flush=True)
        results.add(new == (2 if old != 2 else 1), "project swatch")
    except Exception as error:
        traceback.print_exc()
        bae.shot("label-failed")
        results.add(False,str(error))
        press("Esc")
    try:
        d.ready('c.layer("Blue").selected = true')
        d.hand.click(d.middle("“Blue” · Duration Bar$"))
        from bae_window import press as send_key
        send_key(0x73)
        d.settle()
        bae.shot("modes")
        before=d.rect("“Blue” · Mode$")
        edge=d.middle("Column Width · Modes$")
        d.hand.drag(edge,(edge[0]+80,edge[1]))
        d.settle()
        bae.shot("wider")
        after=d.rect("“Blue” · Mode$")
        print("mode",before,after,flush=True)
        results.add(abs((after[2]-after[0])-(before[2]-before[0])-40)<3, "mode width")
    except Exception as error:
        traceback.print_exc()
        bae.shot("mode-failed")
        results.add(False,str(error))
    results.end(bae)


if __name__ == "__main__":
    main()
