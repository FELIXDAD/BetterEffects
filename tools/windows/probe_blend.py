"""Verify the last native blending mode can be seen, selected, and undone."""
import os
import re
import sys
import time
from pathlib import Path

from bae_window import Bae, U, until
from press_keys import press
from use_mouse import Mouse, middle


def check(exe):
    os.environ["BAE_LANG"] = "en"
    folder = Path("out/probe_blend").resolve()
    folder.mkdir(parents=True, exist_ok=True)
    b = Bae(str(Path(exe).resolve()), str(folder), {
        "startup_repair.enable_home_screen": False,
        "previews.cache_frames_when_idle": False,
    })
    try:
        until(b.endpoint, 90, "endpoint")
        b.prepared(180)
        b.front()
        d = Mouse(b, "")
        ready = d.script("""
            var c=app.project.items.addComp("Mode",640,360,1,6,25);
            var card=c.layers.addSolid([0.3,0.6,0.9],"Card",120,96,1);
            c.openInViewer(); card.selected=true; "scene ready";
        """)
        assert "scene ready" in ready, ready[:400]
        d.settle()
        d.hand.click(d.middle("^Layer$", (0, 20, 700, 50)))

        def item(title):
            def find():
                return [r for h in d.menus() for name, *r in d.inside(h)
                        if re.match("^" + re.escape(title) + r"($|\s)", name) and r[2] > r[0]]
            return until(find, 12, title)[-1]

        d.hand.put(*middle(item("Blending Mode")))
        bottom = item("Luminescent Premul")
        top = item("Normal")
        time.sleep(1)
        b.shot("native_menu")
        print("first and last modes", top, bottom, flush=True)
        for left, y, right, base in (top, bottom):
            assert 0 <= left < right <= U.GetSystemMetrics(0)
            assert 0 <= y < base <= U.GetSystemMetrics(1)
        x, y = middle(bottom)
        d.hand.put(x, y)
        d.hand.click((x, y))
        d.settle()

        def verify(mode):
            state = d.script("app.project.activeItem.layer(1).blendingMode === BlendingMode." +
                             mode + " ? 'mode matched' : 'mode differs';")
            print(mode, state[:300], flush=True)
            assert "mode matched" in state, state[:300]

        verify("LUMINESCENT_PREMUL")
        b.shot("last_mode")
        press("Ctrl+Z")
        d.settle()
        verify("NORMAL")
        b.shot("undo")
        print("RESULT ok native Layer menu reaches last blending mode and restores Normal")
        print("RESULT failed: 0")
    except Exception:
        b.shot("failure")
        print("RESULT failed: 1")
        raise
    finally:
        b.process.kill()
        b.process.wait(20)
        b.log.close()


if __name__ == "__main__":
    check(sys.argv[1])
