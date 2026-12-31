"""Real 3D gizmo drags and 1:1 viewer captures on an isolated Windows desktop.

    python tools/windows/gizmo_3d.py path/to/bae.exe output [--baseline | --turns]
"""

import os
from pathlib import Path
import sys
import time

from PIL import ImageGrab

from bae_window import Bae, until
from guides_and_axes import comp_named, result
from use_mouse import Mouse, VIEWER, press


SCENE = """
var c=app.project.items.addComp("KEYS",800,600,1,4,25);
var a=c.layers.addSolid([0.48,0.48,0.48],"Card",360,240,1);
a.threeDLayer=true;
c.openInViewer();
a.selected=true;
"made";
"""
CARD = comp_named("KEYS") + 'var a=g.layer("Card"), t=a.property("ADBE Transform Group"); '
CAMERA = """
var cam=g.layers.addCamera("Eye",[400,300]);
var ct=cam.property("ADBE Transform Group");
ct.property("ADBE Position").setValue([100,150,-900]);
ct.property("ADBE Point of Interest").setValue([400,300,0]);
cam.property("ADBE Camera Options Group").property("ADBE Camera Zoom").setValue(900);
cam.selected=false;
a.selected=true;
"""


def centre(rect):
    """Find the grey card by its long rows, independently of gizmo size."""
    im = ImageGrab.grab(rect).convert("RGB")
    rows = []
    for y in range(im.height):
        xs = []
        for x in range(im.width):
            r, g, b = im.getpixel((x, y))
            if 105 <= r <= 145 and abs(g - r) <= 1 and abs(b - r) <= 1:
                xs.append(x)
        if len(xs) > 250 and 345 <= xs[-1] - xs[0] <= 370:
            rows.append(((xs[0] + xs[-1] + 1) // 2, y))
    if len(rows) < 200:
        return None
    # The dotted outline can move the grey bounding box by a pixel.
    # Refine it using the symmetric blue end cap in the front view.
    cx = rows[len(rows) // 2][0]
    cy = (rows[0][1] + rows[-1][1] + 1) // 2
    tip = []
    for y in range(cy - 10, cy + 10):
        for x in range(cx - 10, cx + 10):
            r, g, b = im.getpixel((x, y))
            if b > 190 and b - max(r, g) > 55:
                tip.append((x, y))
    if not tip:
        return None
    xs, ys = zip(*tip)
    return (rect[0] + (min(xs) + max(xs) + 1) // 2,
            rect[1] + (min(ys) + max(ys) + 1) // 2)


def exercise(d, out, baseline, turns):
    assert "made" in d.script(SCENE)
    d.settle()
    d.hand.click(d.tab("composition"))
    press("/")
    d.hand.go((250, 300))
    d.settle()
    rect = d.rect("^Composition$", VIEWER)
    x, y = until(lambda: centre(rect), 12, "360 x 240 card at 100%")
    print("centre", x, y, flush=True)

    def capture(name):
        d.hand.go((250, 300))
        d.settle()
        # The software renderer may still be showing a previous frame after
        # the property is committed. Check the card itself at two heights.
        expected = {"front": (360, 360), "Y30": (314, 314), "Y80": (64, 64),
                    "tilt": (207, 194), "camera": (324, 315)}[name]

        def painted():
            frame = ImageGrab.grab((x-220, y-160, x+220, y+160)).convert("RGB")
            for row, width in zip((70, 250), expected):
                xs = []
                for col in range(frame.width):
                    r, g, b = frame.getpixel((col, row))
                    if 100 < r < 145 and abs(g-r) < 2 and abs(b-r) < 2:
                        xs.append(col)
                if not xs or abs(xs[-1] - xs[0] + 1 - width) > 12:
                    return None
            return frame

        # Give the script presence cursor time to disappear.
        time.sleep(7)
        frame = until(painted, 40, None)
        if frame is None:
            failures.append(name)
            frame = ImageGrab.grab((x-220, y-160, x+220, y+160))
        frame.save(out / (name + ".png"))

    def read(attr):
        answer = result(d, CARD + f't.property("ADBE {attr}").value.join(",");')
        return [float(v) for v in answer.split(",")]

    def set_scene(script):
        answer = result(d, CARD + script + '"updated";')
        assert answer == "updated", answer
        d.settle()

    failures = []
    capture("front")
    for tool, start, delta, axis, expected in [
        ("V", (0, -30), (9, 7), 0, 8.4),
        ("W", (30, 0), (9, 7), 1, -10.8),
    ]:
        press(tool)
        d.settle()
        sx, sy = x + start[0], y + start[1]
        d.hand.drag((sx, sy), (sx + delta[0], sy + delta[1]))
        d.settle()
        angles, pos = read("Orientation"), read("Position")
        print(tool, start, angles, pos, flush=True)
        if abs((angles[axis] - expected + 180) % 360 - 180) > 0.3 or pos != [400, 300, 0]:
            failures.append(tool)
        if angles != [0, 0, 0] or pos != [400, 300, 0]:
            press("Ctrl+Z")
            d.settle()
            assert read("Orientation") == [0, 0, 0] and read("Position") == [400, 300, 0]
    press("V")
    for angle in [30, 80, 0]:
        set_scene(f't.property("ADBE Rotate Y").setValue({angle});')
        if angle:
            capture(f"Y{angle}")
    if turns:
        d.hand.drag((x, y), (x + 60, y + 35))
        d.settle()
        position = read("Position")
        print("depth", position, flush=True)
        if position != [400, 300, 60]:
            failures.append("depth")
        press("Ctrl+Z")
        d.settle()
        assert read("Position") == [400, 300, 0]
        set_scene('t.property("ADBE Rotate X").setValue(20);'
                  't.property("ADBE Rotate Y").setValue(30);'
                  't.property("ADBE Rotate Z").setValue(15);')
        capture("tilt")
        for start, end, attr, expected in [
            ((-15, -32), (3, -52), "Orientation", [339.957, 348.544, 7.115]),
            ((19, 40), (38, 37), "Orientation", [2.951, 344.523, 352.364]),
            ((59, -25), (68, -2), "Orientation", [9.587, 355.896, 15.018]),
            ((65, 31), (110, 53), "Scale", [166.683, 100, 100]),
            ((18, -67), (-18, 80), "Scale", [100, -126.607, 100]),
            ((-40, 23), (3, -3), "Scale", [100, 100, -9.476]),
        ]:
            d.hand.drag((x + start[0], y + start[1]), (x + end[0], y + end[1]))
            d.settle()
            actual = read(attr)
            print(start, attr, actual, flush=True)
            if any(abs(a - b) > 0.5 for a, b in zip(actual, expected)):
                failures.append(start)
            press("Ctrl+Z")
            d.settle()
            assert read("Orientation") == [0, 0, 0] and read("Scale") == [100, 100, 100]
        set_scene('t.property("ADBE Rotate X").setValue(0);'
                  't.property("ADBE Rotate Y").setValue(0);'
                  't.property("ADBE Rotate Z").setValue(0);')
    set_scene(CAMERA)
    capture("camera")
    if not baseline:
        assert not failures, failures


def main():
    out = Path(sys.argv[2]).resolve()
    out.mkdir(parents=True, exist_ok=True)
    bae = Bae(os.path.abspath(sys.argv[1]), str(out), {
        "startup_repair.enable_home_screen": False,
        "appearance.language": "en",
        "previews.cache_frames_when_idle": False,
        "appearance.show_tool_tips": False,
    })
    try:
        until(bae.endpoint, 90, "endpoint")
        bae.prepared()
        bae.front()
        d = Mouse(bae, "")
        d.hand.frame = 0.3
        exercise(d, out, "--baseline" in sys.argv, "--turns" in sys.argv)
    except Exception:
        bae.shot("failure")
        raise
    finally:
        bae.process.kill()
        bae.process.wait(20)


if __name__ == "__main__":
    main()
