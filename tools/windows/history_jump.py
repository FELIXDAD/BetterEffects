"""Exercise multi-step history from a real Windows menu."""
import os
import sys
import time
import traceback

from bae_window import Bae, Results, U, until
from use_mouse import Mouse, press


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
    try:
        from guides_and_axes import result
        for i in range(3):
            d.script(f'app.project.items.addFolder("History{i}"); "done"')
        d.settle()
        for verb, index, expect in [("Undo", 2, 0), ("Redo", 0, 3)]:
            d.menu("Edit", "History")
            bae.shot(verb)
            rows = [[n for n in d.inside(w) if n[0].startswith(verb)] for w in d.menus()]
            print(verb, rows, flush=True)
            row = max(rows, key=len)[index]
            _, l, t, r, b = row
            d.hand.go((l + 20, d.hand.at[1]))
            d.hand.click(((l+r)/2, (t+b)/2))
            d.settle()
            count = result(d, 'var n=0; for(var i=1;i<=app.project.numItems;i++) if(app.project.item(i).name.indexOf("History")===0)n++; n')
            print("remaining folders", count, flush=True)
            results.add(int(count)==expect, verb)
    except Exception as error:
        traceback.print_exc()
        bae.shot("missing-history")
        results.add(False,str(error))
    results.end(bae)


if __name__ == "__main__":
    main()
