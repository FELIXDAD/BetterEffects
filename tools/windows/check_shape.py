import os, sys, time
from bae_window import Bae, until, click, HOME_NEW_PROJECT
from use_mouse import Mouse
from press_keys import press

def run(lang):
    os.environ["BAE_LANG"] = lang
    dest = os.path.abspath("shots/"+lang)
    os.makedirs(dest, exist_ok=True)
    b = Bae(os.path.abspath(sys.argv[1]), dest, {"previews.cache_frames_when_idle":False})
    try:
        until(b.endpoint,90,"endpoint")
        time.sleep(6)
        b.front()
        click(*b.at_points(HOME_NEW_PROJECT))
        time.sleep(4)
        b.prepared(180)
        b.front()
        d = Mouse(b,os.path.join(dest,"unused.png"))
        setup = d.script('var c=app.project.items.addComp("Film",640,360,1,2,25); c.openInViewer(); "scene ready";')
        assert "scene ready" in setup, setup[:300]
        d.settle()
        def tap(pattern):
            d.hand.click(d.middle(pattern))
            d.settle()
        l,t,r,bot = d.rect("^(Timeline Layer List|时间轴图层列表)$")
        d.hand.click(((l+r)/2,bot-20*b.scale()), "right")
        d.settle()
        new=d.middle("^(New|新建)( ›)?$")
        d.hand.go(new)
        d.settle()
        if not d.rects("^(Shape Layer|形状图层)(…|[.]{3})?$"):
            d.hand.click(new)
            d.settle()
        left,top,right,bottom = d.rect("^(Shape Layer|形状图层)(…|[.]{3})?$")
        time.sleep(3)
        b.shot("new")
        d.hand.go((left+16,new[1]))
        d.hand.click(((left+right)/2,(top+bottom)/2))
        d.settle()
        add="· (Add:|添加:)$"
        if not d.rects(add):
            tap("· (Expand|展开)$")
        d.middle(add)
        d.middle("· (Transform|变换) · (Reset|重置)$")
        assert not d.rects("· (Contents|内容)$")
        time.sleep(3)
        b.shot("empty")
        tap(add)
        d.middle("^(Rectangle|矩形)$")
        time.sleep(3)
        b.shot("add")
        tap("^(Rectangle|矩形)$")
        d.middle("· (Contents|内容)$")
        d.middle("· (Rectangle Path|矩形路径).*")
        time.sleep(3)
        b.shot("rectangle")
        press("Ctrl+Z")
        d.settle()
        d.middle(add)
        assert not d.rects("· (Contents|内容)$")
        time.sleep(3)
        b.shot("undo")
        prop = 'var layer=app.project.item(1).layer(1);var pos=layer.property("ADBE Transform Group").property("ADBE Position");'
        changed = d.script(prop + 'pos.setValue([120,100]); "moved";')
        assert "moved" in changed, changed[:300]
        d.settle()
        if not d.rects("· (Transform|变换)$"):
            raise AssertionError("no transform")
        tap("· (Transform|变换)$")
        time.sleep(3)
        b.shot("moved")
        tap("· (Transform|变换) · (Reset|重置)$")
        d.hand.go((505,900))
        time.sleep(4)
        d.settle()
        actual = d.script(prop + 'var xy=pos.value; [xy[0],xy[1]];')
        print(lang, "position after reset", actual[:300], flush=True)
        assert "320" in actual and "180" in actual
        time.sleep(3)
        b.shot("reset")
        print(lang, "right-click new, add rectangle, undo and reset successful",flush=True)
    except Exception:
        if "d" in locals():
            print("Labels", [n[0] for n in d.panels.read() if n[1] < 1050][:210], flush=True)
        raise
    finally:
        b.shot("last")
        b.process.kill()
        b.process.wait()

import traceback
failed = []
for lang in ["zh","en"]:
    try:
        run(lang)
    except Exception:
        failed.append(lang)
        traceback.print_exc()
assert not failed, failed
