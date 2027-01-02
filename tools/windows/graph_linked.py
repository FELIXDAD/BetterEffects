"""Exercise Scale with real pointer input in an idle Windows runner.

    python tools/windows/graph_linked.py path/to/bae.exe output
"""

import json
import os
import sys

from bae_window import Bae, until
from guides_and_axes import comp_named, result
from use_mouse import Mouse, TIMELINE, press


def read(d):
    return json.loads(result(d, comp_named("Curves") + """
        var p = g.layer(1).scale, e = p.keyOutTemporalEase(1), v = p.keyValue(1);
        JSON.stringify([[v[0], e[0].speed, e[0].influence],
                        [v[1], e[1].speed, e[1].influence]]);
    """))


def check(d):
    assert result(d, """
        var c = app.project.items.addComp("Curves", 400, 300, 1, 4, 25);
        var l = c.layers.addSolid([0.3,0.5,0.8], "Box", 70, 70, 1);
        var p = l.scale, e = new KeyframeEase(0, 100 / 3);
        p.setValuesAtTimes([1,3], [[100,100],[200,200]]);
        p.setTemporalEaseAtKey(1, [e,e,e]);
        p.setTemporalEaseAtKey(2, [e,e,e]);
        c.openInViewer(); c.time = 0; "made";
    """) == "made"
    until(lambda: d.rects("“Box” · Duration Bar$"), 30, "the layer in the Timeline")
    d.pace()
    keys = d.show("Box", "S", "Scale · Keyframe")
    d.settle()
    x, end = sorted((r[0] + r[2]) / 2 for r in keys)
    d.hand.click(d.middle("“Box” · Scale$", TIMELINE))
    d.settle()
    d.hand.click(d.middle("^Graph Editor$", TIMELINE))
    d.settle()
    _, top, _, bottom = max(d.rects("^Graph Editor$"), key=lambda r: r[2] - r[0])
    # The value graph pads the range by 5% and the plot by 14 points.
    unit = d.bae.scale()
    y = bottom - 14 * unit - (bottom - top - 28 * unit) / 22
    before = read(d)
    d.hand.click((x, y))
    d.settle()
    for state in ("default", "off", "relinked"):
        if state != "default":
            d.hand.click(d.middle("“Box” · Scale · Constrain Proportions$", TIMELINE))
            d.settle()
        for what, start, dx in (("handle", x + (end - x) / 3, 25), ("key", x, 0)):
            d.hand.drag((start, y), (start + dx * unit, y - 25 * unit))
            d.settle()
            a, b = read(d)
            print(state, what, before, "->", a, b, flush=True)
            d.bae.shot(state + "-" + what)
            if what == "handle":
                assert a[0] == before[0][0] and a[1] > 0 and a[2] > before[0][2]
            else:
                assert a[0] > before[0][0] and a[1:] == before[0][1:]
            assert b == (before[1] if state == "off" else a)
            press("Ctrl+Z")
            d.settle()
            assert read(d) == before, "one undo must restore both axes"


if __name__ == "__main__":
    exe, out = map(os.path.abspath, sys.argv[1:3])
    os.makedirs(out, exist_ok=True)
    os.environ["BAE_LANG"] = "en"
    bae = Bae(exe, out, {"startup_repair.enable_home_screen": False, "previews.cache_frames_when_idle": False})
    try:
        until(bae.endpoint, 60, "endpoint")
        bae.prepared()
        bae.front()
        check(Mouse(bae, os.path.join(out, "picture.png")))
    except Exception:
        bae.shot("failed")
        raise
    finally:
        bae.process.kill()
