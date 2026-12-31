"""Hold the shape button and inspect the presented pixels before mouse-up."""
import os
import ctypes as C
from ctypes import wintypes as W
import sys
import time
from pathlib import Path
from PIL import ImageGrab
from bae_window import Bae, until
from use_mouse import Mouse, U

out = Path("flyout").resolve()
out.mkdir(exist_ok=True)
os.environ["BAE_LANG"] = "en"
b = Bae(str(Path(sys.argv[1]).resolve()), str(out), {
    "startup_repair.enable_home_screen": False,
    "previews.cache_frames_when_idle": False,
})
down = False
try:
    assert until(b.endpoint, 90, "endpoint")
    b.front()
    b.prepared(180)
    b.front()
    d = Mouse(b, str(out / "unused.png"))
    toolbar = (0, 40, 710, 80)
    rectangle = "^Rectangle Tool"
    ellipse = "^Ellipse Tool"
    rounded = "^Rounded Rectangle Tool"
    assert until(lambda: d.rects(rectangle, toolbar), 30, "shape tool")
    d.hand.go(d.middle(rectangle, toolbar))
    d.hand.press()
    down = True
    assert until(lambda: d.rects(rounded), 15, "flyout")
    rows = (d.rect(rounded), d.rect(ellipse))
    print("Round and ellipse:", rows, flush=True)
    def score(im, box):
        x, y, r, btm = box
        strip = im.crop((x+4, y+3, r-4, btm-3))
        return sum(n for n, (red, green, blue) in strip.getcolors(100000)
                   if blue - red > 52 and blue > green + 25)
    valid = True
    for i, name in enumerate(("held-second", "held-third")):
        x, y, r, btm = rows[i]
        target=(x+76, (y+btm)//2)
        d.hand.go(target,steps=18)
        here=W.POINT()
        assert U.GetCursorPos(C.byref(here))
        print("cursor",here.x,here.y,"expected",target,flush=True)
        for t in range(24):
            time.sleep(0.14)
            current=ImageGrab.grab().convert("RGB")
            if score(current, rows[i]) > 500:
                break
        if score(current, rows[i]) <= 500:
            current.save(out / (name+"-initial.png"))
            d.hand.go((target[0]+12, target[1]),steps=6)
        time.sleep(0.7)
        assert U.GetAsyncKeyState(1) & 0x8000, "button no longer held"
        im = ImageGrab.grab().convert("RGB")
        im.save(out / (name + ".png"))
        scores = [score(im, box) for box in rows]
        print(name, "blue pixels", scores, flush=True)
        valid &= scores[i] > 500 and scores[1-i] < 100
    d.hand.release()
    down = False
    assert until(lambda: d.rects(ellipse, toolbar) and not d.rects(rounded), 15, "ellipse selected")
    d.settle()
    b.shot("released-ellipse")
    print("Selected", d.rects(ellipse, toolbar), flush=True)
    assert valid
except Exception:
    b.shot("failed")
    raise
finally:
    if down:
        d.hand.release()
    b.process.kill()
    b.process.wait()
