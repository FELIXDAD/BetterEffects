"""Audio choices in the real Render Queue window."""
import os
import re
import sys
import time
from pathlib import Path
from PIL import ImageGrab
from bae_window import Bae, U, CTRL, HOME_NEW_PROJECT, click, press, until, write
from press_keys import Panels

def center(row):
    _, x, y, w, h = row
    return int((x+w)/2), int((y+h)/2)

baseline = "--before" in sys.argv

def run(lang):
    os.environ["BAE_LANG"] = lang
    out = Path("evidence") / ("before" if baseline else lang)
    out.mkdir(parents=True, exist_ok=True)
    bae = Bae(os.path.abspath(sys.argv[1]), str(out.resolve()))
    try:
        assert until(bae.endpoint, 60, "endpoint")
        bae.front()
        panels = Panels(bae.window)
        def find(rx, wait=35):
            def look():
                return next((r for r in panels.read() if r[3] > r[1] and re.search(rx, r[0])), None)
            return until(look, wait, rx)
        time.sleep(5)
        click(*bae.at_points(HOME_NEW_PROJECT))
        time.sleep(5)
        print(bae.tool("script_run", source='var c=app.project.items.addComp("Demo",640,360,1,1,25);c.openInViewer();c.name;')[:160])
        assert until(bae.comps, 45, "comp")
        bae.prepared(95)
        press(CTRL, ord("M"))
        link = find(r" · (Output Module|输出模块)$", 18)
        if not link:
            print(bae.tool("script_run", source='var q=app.project.renderQueue; if(!q.numItems) q.items.add(app.project.activeItem); q.numItems;')[:160])
            press(CTRL,0x12,ord("0"))
            link = find(r" · (Output Module|输出模块)$", 22)
        assert link
        click(*center(link))
        combo = find(r"^(H\.264|PNG Sequence|PNG 序列)$")
        assert combo
        click(*center(combo))
        item = find(r"^AAC \(M4A\)$")
        assert item and find(r"^MP3$") and find(r"^AIFF$")
        print("audio menu", item, flush=True)
        x, y = center(item)
        U.SetCursorPos(x, y)
        time.sleep(4)
        scale = bae.scale()
        def shot(name):
            grab = ImageGrab.grab()
            x0, y0 = combo[1], combo[2]
            box = (max(0,int(x0-155*scale)), max(0,int(y0-112*scale)),
                   min(grab.width, int(x0+535*scale)), min(grab.height,int(y0+612*scale)))
            grab.crop(box).save(out / (name + ".png"))
        shot("menu")
        click(x,y)
        time.sleep(2)
        shot("chosen")
        options=[r for r in panels.read() if re.search(r"^(Format Options|格式选项)",r[0]) and r[3]>r[1]]
        if options:
            click(*center(max(options,key=lambda r:r[2])))
            time.sleep(3)
            shot("options")
            rate=find("^192$", 8)
            if rate:
                click(*center(rate))
                time.sleep(2)
                shot("rates")
    except Exception:
        if "panels" in locals():
            print("controls", [r[0] for r in panels.read()][-70:], flush=True)
        bae.shot("failure")
        raise
    finally:
        bae.process.kill()
        bae.process.wait(20)
        bae.log.close()

bad = []
for lang in (("zh",) if baseline or "--zh" in sys.argv else ("en",)):
    try:
        run(lang)
    except Exception as error:
        import traceback
        traceback.print_exc()
        bad.append(lang)
assert not bad, bad
