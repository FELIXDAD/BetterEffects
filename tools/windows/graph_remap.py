"""Drag Time Remap in both graphs on an idle Windows runner."""

import json
import os
import sys
import time

from bae_window import Bae, until
from guides_and_axes import comp_named, result
from use_mouse import Mouse, TIMELINE, press


def read(d):
    return json.loads(result(d, comp_named("Curves") + """
        var p = g.layer(1).timeRemap;
        JSON.stringify([p.keyTime(2), p.keyValue(2), p.keyInTemporalEase(2)[0].speed]);
    """))


def picture(d, name):
    # A software GPU can still be presenting an earlier drag frame after
    # mouse-up. Read the committed source sample, then let it reach the screen.
    sample = result(d, comp_named("Curves") + """
        var source = g.layer(1).timeRemap.valueAtTime(g.time, true);
        JSON.stringify([g.time, source, Math.floor(source * g.frameRate)]);
    """)
    print(name, "playhead, source seconds and frame", sample, flush=True)
    d.hand.go(d.bae.at((0.42, 0.27)))
    time.sleep(2)
    d.settle()
    d.bae.shot(name)


def check(d):
    assert result(d, """
        var sub = app.project.items.addComp("Inner", 400, 300, 1, 4, 25);
        var b = sub.layers.addSolid([0.3,0.5,0.8], "Box", 120, 65, 1);
        b.rotation.setValuesAtTimes([0,4], [0,180]);
        var c = app.project.items.addComp("Curves", 400, 300, 1, 6, 25);
        var l = c.layers.add(sub);
        l.name = "Remap"; l.timeRemapEnabled = true;
        c.openInViewer(); c.time = 1; "made";
    """) == "made"
    until(lambda: d.rects("“Remap” · Duration Bar$"), 30, "the layer in the Timeline")
    d.pace()
    keys = d.show("Remap", "U", "Time Remap · Keyframe")
    d.settle()
    _, end = sorted((r[0] + r[2]) / 2 for r in keys)
    d.hand.click((end, (keys[0][1] + keys[0][3]) / 2))
    d.settle()
    d.hand.click(d.middle("^Graph Editor$", TIMELINE))
    d.settle()
    _, top, _, bottom = max(d.rects("^Graph Editor$"), key=lambda r: r[2] - r[0])
    unit = d.bae.scale()
    y = top + 14 * unit + (bottom - top - 28 * unit) / 22
    before = read(d)
    picture(d, "value")
    d.hand.drag((end, y), (end - 96 * unit, y + 48 * unit))
    d.settle()
    after = read(d)
    picture(d, "retimed")
    print("Source time", before, "->", after, flush=True)
    assert 0 < after[0] < before[0] and 0 < after[1] < before[1]
    press("Ctrl+Z")
    d.settle()
    assert read(d) == before, "one undo restores time and value"
    d.hand.click(d.middle("^Choose graph type and options$"))
    d.settle()
    d.hand.click(d.middle("^Edit Speed Graph$"))
    d.settle()
    y = (top + bottom) / 2
    picture(d, "speed")
    d.hand.drag((end, y), (end, y - 25 * unit))
    d.settle()
    after = read(d)
    picture(d, "changed-rate")
    print("Playback rate", before, "->", after, flush=True)
    assert after[:2] == before[:2] and after[2] > 1
    press("Ctrl+Z")
    d.settle()
    assert read(d) == before, "one undo restores playback rate"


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
