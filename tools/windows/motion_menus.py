"""Motion menus, mask editing and Home in a real window. Only on an idle Windows runner.

    python tools/windows/motion_menus.py path/to/bae.exe output

The project stays open and unsaved during a visit to Home. The other checks read
the native menu, the names of the icons and the project's actual mask points.
"""

import os
import sys

from PIL import Image

from bae_window import Bae, Results, until, write
from guides_and_axes import result
from market_typing import field
from use_mouse import FIND, RIGHT, Mouse, press


def home(d):
    d.tool("Home")
    d.bae.shot("home")
    assert d.rects("^Open project$"), "the start page did not open"
    press("Esc")
    d.settle()
    assert not d.rects("^Open project$") and d.bar("Blue"), "the project did not return"


def settings(d):
    d.ready('c.layer("Blue").selected = true')
    d.hand.click(d.layer("Blue"))
    d.settle()
    d.hand.click(d.middle("^Layer$", (0, 20, 700, 50)))
    d.settle()
    d.bae.shot("layer-menu")
    names = [n[0] for menu in d.menus() for n in d.inside(menu)]
    assert any(n.startswith("Solid Settings") for n in names), names


def mask(d):
    d.ready('c.layer("Green").selected = true')
    count = FIND.splitlines()[0] + ' c.layer("Green").property("Masks").property(1).property("ADBE Mask Shape").value.vertices.length;'
    assert int(result(d, count)) == 4, "expected the rectangle"
    d.hand.click(d.comp(275, 215))
    d.settle()
    d.bae.shot("point-selected")
    press("Alt+Delete")
    d.settle()
    d.bae.shot("point-removed")
    assert int(result(d, count)) == 3, "the selected vertex was not removed"
    press("Ctrl+Z")
    d.settle()
    assert int(result(d, count)) == 4, "one undo did not restore the point"


def precomp(d):
    d.ready('for (var i = 1; i <= app.project.numItems; i++) if (app.project.item(i).name == "Picture") c.layers.add(app.project.item(i))')
    before = len(d.bae.comps())
    d.hand.click(d.row("Picture"), button="right")
    d.settle()
    d.bae.shot("project-menu")
    d.hand.click(d.middle("^Replace with Precomp$"))
    d.settle()
    assert len(d.bae.comps()) == before + 1, "the wrapper is missing"
    d.bae.shot("precomp")
    press("Ctrl+Z")
    d.settle()
    assert len(d.bae.comps()) == before, "one undo did not remove the wrapper"


def icons(d):
    for query, label in [("Gaussian Blur", "GPU Accelerated"), ("Faded Silver", "Animation Preset")]:
        d.hand.click(field(d))
        press("Ctrl+A")
        write(query)
        d.settle()
        d.bae.shot(query)
        assert d.rects(f"^{label}$", RIGHT), f"missing {label} for {query}"


def main():
    exe, out = map(os.path.abspath, sys.argv[1:3])
    os.makedirs(out, exist_ok=True)
    os.environ["BAE_LANG"] = "en"
    picture = os.path.join(out, "picture.png")
    Image.new("RGB", (120, 90), (255, 140, 0)).save(picture)
    bae = Bae(exe, out, {"startup_repair.enable_home_screen": False, "previews.cache_frames_when_idle": False})
    results = Results()
    until(bae.endpoint, 60, "endpoint")
    bae.prepared()
    bae.front()
    d = Mouse(bae, picture)
    d.scene()
    until(lambda: d.rects("“Blue” · Duration Bar$"), 30, "the project in the Timeline")
    d.pace()
    for check in [home, settings, mask, precomp, icons]:
        try:
            check(d)
            results.add(True, check.__name__)
        except (AssertionError, RuntimeError, TypeError, ValueError) as error:
            results.add(False, f"{check.__name__}: {error}")
            print([n[0] for n in d.panels.read()][:120], flush=True)
            bae.shot("failed-" + check.__name__)
        press("Esc")
        d.settle()
    results.end(bae)


if __name__ == "__main__":
    main()
