"""Run in the GitHub desktop with the same project and client area in both builds."""
import ctypes as C
import ctypes.wintypes as W
import os
from pathlib import Path
import sys
import time
import traceback
from PIL import Image, ImageChops, ImageGrab
from bae_window import Bae, U, until
from press_keys import press
from solid_color import SCENE, color, RED
from use_mouse import Mouse


def run(exe, out, skin):
    out.mkdir(exist_ok=True, parents=True)
    prefs = {"startup_repair.enable_home_screen": False, "previews.cache_frames_when_idle": False,
             "appearance.skin": "adobe" if skin in ("light","darkest") else skin,
             "appearance.color_theme": "light" if skin=="light" else "darkest",
             "appearance.language": "en", "appearance.show_tool_tips": False}
    bae = Bae(exe, str(out), prefs)
    try:
        until(bae.endpoint, 90, "endpoint")
        bae.prepared()
        bae.front()
        d = Mouse(bae, "")
        def capture(name):
            r, o = W.RECT(), W.POINT()
            U.GetClientRect(bae.window, C.byref(r))
            U.ClientToScreen(bae.window, C.byref(o))
            ImageGrab.grab((o.x,o.y,o.x+r.right,o.y+r.bottom)).save(out/(name+".png"))
        assert "made" in d.script(SCENE % "inner")
        d.hand.put(925, 550)
        until(lambda: all(abs(a - b) < 40 for a,b in zip(color(),RED)), 30, "red scene")
        time.sleep(2)
        d.settle()
        capture("main")
        if skin in ("light","darkest"):
            # Move off the project tab before the native menu starts its modal loop.
            x, y = d.middle("^Layer$", (0, 20, 700, 50))
            d.hand.put(x,y)
            d.settle()
            d.menu("Layer")
            until(d.menus, 8, "visible menu")
            time.sleep(2)
            capture("menu")
            press("Esc")
            d.settle()
        d.menu("Layer", "Layer Settings")
        d.rect("^Solid Color$")
        time.sleep(2)
        press("Tab")
        if skin=="darkest":
            # Use a neutral spot to leave the blinking insertion caret.
            d.hand.click((1120,525))
        time.sleep(2)
        d.hand.put(925, 550)
        d.settle()
        capture("dialog")
        if skin == "light":
            d.hand.click(d.middle("^Solid Color$"))
            d.rect("^Hex Color$")
            time.sleep(3)
            d.settle()
            capture("picker")
    finally:
        bae.process.kill()
        bae.process.wait(20)


if __name__ == "__main__":
    root = Path(sys.argv[2])
    failed=[]
    for skin in ("darkest", "light", "claude","codex","dracula","nord"):
        try:
            run(os.path.abspath(sys.argv[1]), root / skin, skin)
        except Exception:
            failed.append(skin)
            traceback.print_exc()
    if root.name == "after":
        for shot in ("main","dialog","menu"):
            old,new = [Image.open(root.parent / version / "darkest" / (shot+".png")).convert("RGB")
                       for version in ("before","after")]
            diff = ImageChops.difference(old,new)
            count = sum(1 for c in diff.getdata() if any(c))
            print("Default client area",shot,"different pixels",count,"bounds",diff.getbbox())
            if old.size != new.size or count:
                failed.append(shot)
    assert not failed, failed
