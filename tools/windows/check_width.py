"""Measure the actual tool group menu in both languages on the Windows desktop."""
import os
import sys
import time
from pathlib import Path
from bae_window import Bae, until
from use_mouse import Mouse, U
from press_keys import press

for lang in ["zh", "en"]:
    out = Path("versions")/lang
    out.mkdir(parents=True,exist_ok=True)
    os.environ["BAE_LANG"]=lang
    b = Bae(str(Path(sys.argv[1]).resolve()),str(out.resolve()),{
        "startup_repair.enable_home_screen":False,
        "memory_cpu.performance_level_asked":True,
        "previews.cache_frames_when_idle":False,
    })
    held=False
    try:
        assert until(b.endpoint,90,"endpoint")
        b.front()
        b.prepared(140)
        b.front()
        d=Mouse(b,str(out/"unused.png"))
        bar=(0,40,710,80)
        for group,tool,last in [
            ("orbit","^(Orbit Around Cursor Tool|绕光标旋转工具)","^(Orbit Around Camera POI Tool|绕摄像机目标点旋转工具)"),
            ("pen","^(Pen Tool|钢笔工具)","^(Mask Feather Tool|蒙版羽化工具)"),
            ("shape","^(Rectangle Tool|矩形工具)","^(Ellipse Tool|椭圆工具)")]:
            assert until(lambda:d.rects(tool,bar),25,tool)
            start=d.middle(tool,bar)
            d.hand.go(start)
            d.hand.press()
            held=True
            assert until(lambda:d.rects(last),18,last)
            time.sleep(0.7)
            x,y,r,btm=d.rect(last)
            d.hand.go((x+65,(y+btm)/2),steps=14)
            time.sleep(1.0)
            assert U.GetAsyncKeyState(1)&0x8000
            b.shot(group)
            print(lang,group,"row",r-x,"scale",b.scale(),flush=True)
            assert 219<=(r-x)/b.scale()<380
            d.hand.go(start if group == "pen" else (790,560))
            d.hand.release()
            held=False
            time.sleep(0.9)
            assert d.rects(last) and d.rects(tool,bar), "released without changing tool"
            b.shot(group+"-kept")
            if group=="pen":
                press("Esc")
            else:
                d.hand.click((790,560))
            assert until(lambda:not d.rects(last),15,"dismiss")
    except BaseException:
        b.shot("failed")
        print([n[0] for n in d.panels.read() if 35 < n[2] < 210][:40],flush=True)
        raise
    finally:
        if held:
            d.hand.release()
        b.process.kill()
        b.process.wait()
