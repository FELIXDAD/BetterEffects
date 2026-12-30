"""HEVC in the real Render Queue window on a hosted Windows runner."""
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
        item = find(r"^QuickTime$" if baseline else r"^H\.265 \(HEVC\)$")
        assert item
        before = find(r"^H\.264$")
        print("HEVC menu", item, "H264", before, flush=True)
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
        if baseline:
            assert not any("HEVC" in r[0] for r in panels.read())
            return
        def search(anchor, item):
            candidates = [r for r in panels.read() if r[0] in ("Search","搜索") and abs(r[1]-anchor[1])<55*scale and r[2]<item[2]]
            if candidates:
                click(*center(max(candidates,key=lambda r:r[2])))
            else:
                print("Search box not labeled, using popup focus")
        search(combo, item)
        write("265" if lang == "zh" else "HEVC")
        assert until(lambda: not any(r[0]=="QuickTime" for r in panels.read()), 24, "filtered")
        assert find(r"^H\.265 \(HEVC\)$")
        time.sleep(2)
        shot("filtered")
        if lang == "zh":
            return
        press(CTRL, ord("A"))
        write("QuickTime")
        qt = find(r"^QuickTime$")
        assert qt
        click(*center(qt))
        time.sleep(3)
        options = find(r"^(Format Options|格式选项)")
        assert options
        click(*center(options))
        video = find(r"^(Animation|动画)$")
        assert video
        click(*center(video))
        hevc = find(r"^H\.265 \(HEVC\)$")
        assert hevc
        U.SetCursorPos(*center(hevc))
        time.sleep(3)
        shot("quicktime")
        search(video, hevc)
        write("hevc" if lang == "zh" else "265")
        assert until(lambda: not any(r[0]=="Apple ProRes 422" for r in panels.read()), 24, "filtered QT")
        assert find(r"^H\.265 \(HEVC\)$")
        time.sleep(2)
        shot("qt-filtered")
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
