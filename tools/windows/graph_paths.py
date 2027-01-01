"""Exercise path graphs via the accessibility tree and real Windows mouse input."""

import json
import os
import sys
import time
import traceback

from bae_window import Bae, until
from guides_and_axes import comp_named, result
from use_mouse import Mouse, TIMELINE, press


def click(d, pattern, where=None):
    d.hand.click(d.middle(pattern, where))
    d.settle()


def picture(d, name):
    d.hand.go(d.bae.at((0.42, 0.27)))
    time.sleep(2)
    d.settle()
    d.bae.shot(name)


def path_case(d, vector):
    if vector:
        tag = "vector"
        layer = """
            var l = c.layers.addShape();
            l.name = "Triangle";
            l.property("ADBE Root Vectors Group").addProperty("ADBE Vector Group");
            l.property("ADBE Root Vectors Group").property(1).property("ADBE Vectors Group").addProperty("ADBE Vector Shape - Group");
            l.property("ADBE Root Vectors Group").property(1).property("ADBE Vectors Group").addProperty("ADBE Vector Graphic - Fill");
        """
        prop = 'l.property("ADBE Root Vectors Group").property(1).property("ADBE Vectors Group").property("ADBE Vector Shape - Group").property("ADBE Vector Shape")'
    else:
        tag = "mask"
        layer = """
            var l = c.layers.addSolid([0.3,0.5,0.8], "Triangle", 400, 300, 1);
            l.property("ADBE Mask Parade").addProperty("ADBE Mask Atom");
        """
        prop = 'l.property("ADBE Mask Parade").property(1).property("ADBE Mask Shape")'
    made = result(d, """
        var c = app.project.items.addComp("Morph", 400, 300, 1, 6, 25);
    """ + layer + "var p = " + prop + ";" + """
        var a = new Shape(), b = new Shape();
        a.vertices = [[0,0],[80,0],[40,100]];
        b.vertices = [[100,0],[180,0],[140,100]];
        a.closed = b.closed = true;
        p.setValueAtTime(1,a); p.setValueAtTime(4,b);
        p.setTemporalEaseAtKey(1,[new KeyframeEase(0,100/3)]);
        p.setTemporalEaseAtKey(2,[new KeyframeEase(0,100/3)]);
        c.openInViewer(); c.time = 2.48; "made";
    """)
    assert made == "made", made

    def read():
        script = comp_named("Morph") + "var l = g.layer(1), p = " + prop + ";"
        return json.loads(result(d, script + """
            var e = """ + ("p.keyInTemporalEase(2)" if vector else "p.keyOutTemporalEase(1)") + """[0];
            JSON.stringify([e.speed, e.influence, p.valueAtTime(2.5,true).vertices[0][0],
                            p.keyValue(1).vertices, p.keyValue(2).vertices, p.keyTime(1), p.keyTime(2)]);
        """))

    until(lambda: d.rects("“Triangle” · Duration Bar$"), 30, "the path layer")
    d.pace()
    keys = d.show("Triangle", "U", ".* · Keyframe")
    d.settle()
    a, b = sorted(keys, key=lambda r: r[0])
    x1, x2 = [(r[0] + r[2]) / 2 for r in (a, b)]
    target = b if vector else a
    d.hand.click(((target[0] + target[2]) / 2, (target[1] + target[3]) / 2))
    d.settle()
    assert len(json.loads(d.selection())["keyframes"]) == 1, d.selection()
    click(d, "^Graph Editor$", TIMELINE)
    picture(d, tag + "-speed")
    _, top, _, bottom = max(d.rects("^Graph Editor$"), key=lambda r: r[2] - r[0])
    unit = d.bae.scale()
    y = bottom - 14 * unit - (bottom - top - 28 * unit) / 22
    arm = x2 - (x2-x1)/3 if vector else x1 + (x2-x1)/3
    before = read()
    print(tag, "before", before, "arm", arm, y, flush=True)
    assert abs(before[2]-50) < 0.01
    d.hand.drag((arm, y), (arm + (-18 if vector else 18)*unit, y - 32*unit))
    d.settle()
    picture(d, tag + "-dragged")
    after = read()
    print(tag, "after", after, flush=True)
    assert after[0] > 0 and after[1] > before[1] and after[3:] == before[3:]
    assert after[2] < 49 if vector else after[2] > 51
    click(d, "^Choose graph type and options$")
    click(d, "^Edit Value Graph$")
    picture(d, tag + "-progress")
    d.hand.drag((x2, top + bottom - y), (x2 - 20*unit, top + bottom - y + 22*unit))
    d.settle()
    assert read() == after
    press("Ctrl+Z")
    d.settle()
    assert read() == before
    print(tag, "read-only progress and single undo OK", flush=True)


if __name__ == "__main__":
    exe, out = map(os.path.abspath, sys.argv[1:3])
    os.makedirs(out, exist_ok=True)
    os.environ["BAE_LANG"] = "en"
    failures = []
    for vector in [False, True]:
        bae = Bae(exe, out, {"startup_repair.enable_home_screen": False,
                            "previews.cache_frames_when_idle": False})
        try:
            until(bae.endpoint, 60, "endpoint")
            bae.prepared()
            bae.front()
            d = Mouse(bae, os.path.join(out, "picture.png"))
            path_case(d, vector)
        except Exception as exc:
            traceback.print_exc()
            bae.shot(("vector" if vector else "mask") + "-failure")
            failures.append(str(exc))
        finally:
            bae.process.kill()
            bae.process.wait(40)
            bae.log.close()
    assert not failures, failures
