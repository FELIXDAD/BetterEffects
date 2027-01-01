"""Drag the last Rotation handle at zero speed on an idle Windows runner."""

import json
import os
import sys

from bae_window import Bae, until
from guides_and_axes import comp_named, result
from use_mouse import Mouse, TIMELINE, press


def read(d):
    return json.loads(result(d, comp_named("Curves") + """
        var p = g.layer(1).rotation, a = p.keyOutTemporalEase(1)[0], b = p.keyInTemporalEase(2)[0];
        JSON.stringify([p.keyTime(1), p.keyTime(2), p.keyValue(1), p.keyValue(2),
                        a.speed, a.influence, b.speed, b.influence]);
    """))


def check(d):
    assert result(d, """
        var c = app.project.items.addComp("Curves", 400, 300, 1, 4, 25);
        var l = c.layers.addSolid([0.3,0.5,0.8], "Box", 70, 70, 1);
        var p = l.rotation;
        p.setValuesAtTimes([1,3], [0,45]);
        p.setTemporalEaseAtKey(1, [new KeyframeEase(45, 100/3)]);
        p.setTemporalEaseAtKey(2, [new KeyframeEase(0, 100/3)]);
        c.openInViewer(); c.time = 0; "made";
    """) == "made"
    until(lambda: d.rects("“Box” · Duration Bar$"), 30, "the layer in the Timeline")
    d.pace()
    keys = d.show("Box", "R", "Rotation · Keyframe")
    d.settle()
    x, end = sorted((r[0] + r[2]) / 2 for r in keys)
    d.hand.click(d.middle("“Box” · Rotation$", TIMELINE))
    d.settle()
    d.hand.click(d.middle("^Graph Editor$", TIMELINE))
    d.settle()
    d.hand.click(d.middle("^Choose graph type and options$"))
    d.settle()
    d.hand.click(d.middle("^Edit Speed Graph$"))
    d.settle()
    d.bae.shot("both-selected")
    assert len(json.loads(d.selection())["keyframes"]) == 2, d.selection()
    _, top, _, bottom = max(d.rects("^Graph Editor$"), key=lambda r: r[2] - r[0])
    unit = d.bae.scale()
    y = bottom - 14 * unit - (bottom - top - 28 * unit) / 22
    before = read(d)
    d.hand.click((end, y))
    d.settle()
    d.bae.shot("last-only")
    assert len(json.loads(d.selection())["keyframes"]) == 1, d.selection()
    arm = end - (end - x) / 3
    d.hand.drag((arm, y), (arm - 27 * unit, y - 25 * unit))
    d.settle()
    d.bae.shot("dragged")
    after = read(d)
    print("Rotation", before, "->", after, flush=True)
    assert before[:6] == after[:6] and after[6] > 0 and after[7] > before[7]
    press("Ctrl+Z")
    d.settle()
    assert read(d) == before, "one undo restores the endpoint"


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
