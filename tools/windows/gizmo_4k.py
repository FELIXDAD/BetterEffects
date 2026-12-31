import os
from pathlib import Path
import sys
import time

from PIL import ImageGrab

from bae_window import Bae, until, U
from guides_and_axes import comp_named, result
from use_mouse import Mouse, VIEWER, press


SCENE = """
var c=app.project.items.addComp("KEYS",3840,2160,1,4,25);
var a=c.layers.addSolid([0.48,0.48,0.48],"Card",1600,1080,1);
a.threeDLayer=true;
var t=a.property("ADBE Transform Group");
t.property("ADBE Rotate X").setValue(20);
t.property("ADBE Rotate Y").setValue(30);
t.property("ADBE Rotate Z").setValue(15);
c.openInViewer();
a.selected=true;
"made";
"""

def longest(seq):
    left = 0
    best = (0, 0)
    for i, p in enumerate(seq):
        if max(p) > 10:
            left = i + 1
        elif i + 1 - left > best[1] - best[0]:
            best = left, i + 1
    return best


def bounds():
    im = ImageGrab.grab().convert('RGB')
    y0,y1 = longest(im.getpixel((480,y)) for y in range(im.height))
    if y1-y0 < 570:
        return None
    x0,x1 = longest(im.getpixel((x,y0+22)) for x in range(im.width))
    if abs(x1-x0 - (y1-y0)*16/9)>12:
        return None
    x,y = (x0+x1+1)//2, (y0+y1+1)//2
    if not 95 < im.getpixel((x+120,y))[0] < 145:
        return None
    print("black rectangle", x0,y0,x1,y1, "center", x,y, "height",y1-y0,"fit", (y1-y0)/21.6)
    return x,y,y1-y0


def exercise(d, out, *_):
    assert "made" in d.script(SCENE)
    d.settle()
    d.hand.click(d.tab("composition"))
    d.hand.go((950,400))
    press("`")
    d.settle()
    d.hand.go((155,80))
    U.ShowWindow(d.bae.window,9)
    time.sleep(1)
    height = 984
    for attempt in range(2):
        U.MoveWindow(d.bae.window,0,0,1900,height,True)
        d.settle()
        press("Shift+/")
        d.settle()
        time.sleep(8)
        d.bae.shot("fitted"+str(attempt))
        x,y,h = until(bounds,45,"black composition")
        if abs(h-794)<=1:
            break
        height += 794-h
    box=x-220,y-160,x+220,y+160
    ImageGrab.grab(box).save(out/"fit.png")
    d.hand.go((x,y))
    press("/")
    d.settle()
    time.sleep(4)
    press(".")
    d.hand.go((180,80))
    d.settle()
    time.sleep(8)
    def zoomed():
        im=ImageGrab.grab().convert("RGB")
        if all(100 < im.getpixel((x+dx,y+dy))[0] < 145 for dx in [-655,655] for dy in [-310,310]):
            return im
    im=until(zoomed,45,"full grey 200%")
    d.bae.shot("zoomed")
    assert im is not None
    im.crop(box).save(out/"zoom200.png")
    assert abs(h-794)<4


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
