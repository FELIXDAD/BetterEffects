"""Pull both ends of a straight motion path in a real Windows window.

    python tools/windows/pen_motion.py path/to/bae.exe output_folder

Uses the desktop pointer and keyboard. Run on an unattended test desktop.
"""

import os
from pathlib import Path
import sys

from PIL import ImageChops, ImageGrab

from bae_window import Bae, until
from guides_and_axes import comp_named, result
from use_mouse import Mouse, VIEWER, press


SCENE = """
var c=app.project.items.addComp("KEYS",640,360,1,4,25);
var a=c.layers.addSolid([0,1,0],"Card",80,80,1);
var p=a.property("ADBE Transform Group").property("ADBE Position");
p.setValueAtTime(0,[120,180]);
p.setValueAtTime(2,[520,180]);
for(var i=1;i<=2;i++){
    p.setSpatialAutoBezierAtKey(i,false);
    p.setSpatialContinuousAtKey(i,false);
    p.setSpatialTangentsAtKey(i,[0,0],[0,0]);
}
c.openInViewer();
c.time=2;
a.selected=true;
"made";
"""
READ = comp_named("KEYS") + """
var p=g.layer("Card").property("ADBE Transform Group").property("ADBE Position");
var v=[g.time,p.numKeys];
for(var i=1;i<=p.numKeys;i++){
    v=v.concat(p.keyValue(i).slice(0,2),p.keyInSpatialTangent(i).slice(0,2),
               p.keyOutSpatialTangent(i).slice(0,2));
}
v.join(",");
"""


def centre(rect):
    """Use the solid's own pixels to find both endpoints at 100%."""
    r, g, b = ImageGrab.grab(rect).convert("RGB").split()
    green = ImageChops.subtract(g, ImageChops.lighter(r, b)).point(lambda c: 255 if c > 160 else 0)
    box = green.getbbox()
    if box:
        x, y, right, bottom = box
        if abs(right - x - 80) <= 2 and abs(bottom - y - 80) <= 2:
            return rect[0] + (x + right) // 2, rect[1] + (y + bottom) // 2
    return None


def check(d, first, last):
    raw = result(d, READ)
    print("position keys and handles", raw, flush=True)
    actual = [float(x) for x in raw.split(",")]
    expected = [2, 2, 120, 180, *first, 520, 180, *last]
    assert len(actual) == len(expected)
    assert all(abs(n - e) <= 2 for n, e in zip(actual, expected)), (actual, expected)
    assert actual[0:2] == [2, 2]


def exercise(d):
    assert "made" in d.script(SCENE)
    d.settle()
    d.hand.click(d.tab("composition"))
    press("/")
    d.hand.go((250, 300))
    d.settle()
    rect = d.rect("^Composition$", VIEWER)
    x, y = until(lambda: centre(rect), 12, "80 x 80 card at 100 percent")
    assert x - 460 > rect[0] and x + 60 < rect[2]
    print("start and playhead", (x - 400, y), (x, y), flush=True)
    zero = (0, 0, 0, 0)
    first, last = (-48, 48, 48, -48), (-48, -48, 48, 48)
    check(d, zero, zero)
    # The script endpoint may answer before the software renderer catches
    # up. Wait for the toolbar to actually show Pen as the active tool.
    rect = d.rect("^Pen Tool", (0, 45, 700, 80))
    press("G")

    def pen_active():
        im = ImageGrab.grab(rect).convert("RGB")
        return sum(b > 190 and b - r > 90 for r, _, b in im.getdata()) > 40

    assert until(pen_active, 40, "active Pen button")
    d.bae.shot("straight")
    for tag, start, dx in (("start", x - 400, 48), ("playhead", x, -48)):
        d.hand.go((start, y))
        d.settle()
        # A patch midway along the new handle. The pointer never covers it.
        mx = start + dx // 2
        patch = (mx - 6, y - 30, mx + 6, y - 18)
        before = ImageGrab.grab(patch)
        d.hand.press()
        try:
            d.settle()
            d.hand.go((start + dx // 4, y - 12))
            d.settle()
            d.hand.go((start + dx, y - 48), 20)
            changed = until(lambda: ImageChops.difference(ImageGrab.grab(patch), before).getbbox(),
                            40, tag + " tangent while held")
            d.bae.shot(tag + "-held")
        finally:
            d.hand.release()
        d.hand.go((250, 300))
        d.settle()
        d.bae.shot(tag + "-released")
        check(d, first, last if tag == "playhead" else zero)
        assert changed, tag
    for remaining in (first, zero):
        press("Ctrl+Z")
        d.settle()
        check(d, remaining, zero)
    d.bae.shot("undone")


def main():
    out = Path(sys.argv[2]).resolve()
    out.mkdir(parents=True, exist_ok=True)
    bae = Bae(os.path.abspath(sys.argv[1]), str(out), {
        "startup_repair.enable_home_screen": False,
        "appearance.language": "en",
        "previews.cache_frames_when_idle": False,
        "appearance.show_tool_tips": False,
    }, log="info,bae::viewer::input=debug")
    try:
        until(bae.endpoint, 90, "endpoint")
        bae.prepared()
        bae.front()
        d = Mouse(bae, "")
        d.hand.frame = 0.3
        exercise(d)
    except Exception:
        bae.shot("failure")
        raise
    finally:
        bae.process.kill()
        bae.process.wait(20)
        for line in Path(bae.log.name).read_text(errors="replace").splitlines():
            if "viewer" in line and "effective" in line:
                print(line, flush=True)


if __name__ == "__main__":
    main()
