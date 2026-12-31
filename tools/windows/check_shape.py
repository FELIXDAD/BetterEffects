"""A selected shape, the Properties swatch and the Tools swatch in the live window."""
import os, sys, time
from pathlib import Path
from PIL import ImageGrab
from bae_window import Bae, until
from use_mouse import Mouse, U, press

out = Path("versions/shape").resolve()
out.mkdir(parents=True, exist_ok=True)
os.environ["BAE_LANG"]="en"
b = Bae(str(Path(sys.argv[1]).resolve()),str(out),{
    "startup_repair.enable_home_screen":False, "memory_cpu.performance_level_asked":True,
    "appearance.use_system_color_picker":False, "previews.cache_frames_when_idle":False,
})
held=False
try:
    assert until(b.endpoint,90,"endpoint")
    b.front()
    b.prepared(180)
    b.front()
    d=Mouse(b,str(out/"unused.png"))
    print(d.script("""
var c=app.project.items.addComp("Fill Preview",960,540,1,3,25);
var l=c.layers.addShape(); l.name="Swatches";
var g=l.property("ADBE Root Vectors Group").addProperty("ADBE Vector Group");
g.name="Sample";
var v=g.property("ADBE Vectors Group");
var r=v.addProperty("ADBE Vector Shape - Rect");
r.property("ADBE Vector Rect Size").setValue([850,430]);
var f=v.addProperty("ADBE Vector Graphic - Fill");
f.property("ADBE Vector Fill Color").setValue([0,1,0]);
g.property("ADBE Vector Transform Group").property("ADBE Vector Position").setValue([0,0]);
l.property("Transform").property("Position").setValue([480,270]);
c.openInViewer(); l.selected=true; "ready";
""")[:500],flush=True)
    time.sleep(1.0)
    if not d.rects("^Fill Color",(0,35,1800,80)):
        d.hand.click(d.layer("Swatches"))
    right=(1200,80,1920,970)
    group="^(Sample|Group 1|Rectangle 1)$"
    if not d.rects(group,right) and d.rects("^Properties",right):
        d.hand.click(d.middle("^Properties",right))
    assert until(lambda:d.rects(group,right),15,"shape group")
    d.hand.click(d.middle(group,right))
    time.sleep(1)
    def prop():
        return next((r for r in d.rects("^Fill Color",right) if 13<=r[2]-r[0]<=21),None)
    for n in range(5):
        if prop():
            break
        d.hand.wheel((1730,330),-2)
    bar=d.rect("^Fill Color",(0,35,1800,80))
    board=prop()
    print("swatches",bar,board,flush=True)
    def mid(r):
        return ((r[0]+r[2])//2,(r[1]+r[3])//2)
    # Large regions left and right of the centered picker.
    def matched(im, color):
        def near(c):
            return max(abs(a-b) for a,b in zip(c,color))<=3
        return sum(n for box in [(340,125,696,574),(1220,125,1440,574)] for n,c in im.crop(box).getcolors(999999) if near(c))
    def take(name, original):
        for i in range(25):
            time.sleep(.25)
            im=ImageGrab.grab().convert("RGB")
            tb=im.getpixel(mid(bar))
            pr=im.getpixel(mid(board)) if board else None
            count=matched(im,tb)
            if tb==pr and ((tb==(0,255,0))==original) and count>3000:
                break
        print(name,tb,pr,count,flush=True)
        im.save(out/(name+".png"))
        return tb==pr and ((tb==(0,255,0))==original) and count>3000
    passed=[take("00_original",True)]
    for cancel in [True,False]:
        d.hand.click(mid(bar))
        x,y,r,bt=d.rect("^Color Field$")
        d.hand.go((x+180,y+20))
        d.hand.press()
        held=True
        d.hand.go((x+106,y+60),steps=26)
        assert U.GetAsyncKeyState(1)&0x8000
        if cancel:
            passed.append(take("01_held",False))
        d.hand.release()
        held=False
        if cancel:
            press("Esc")
        else:
            d.hand.click(d.middle("^OK$"))
        assert until(lambda:not d.rects("^Color Field$"),15,"dialog dismissed")
        time.sleep(1)
        if cancel:
            passed.append(take("02_cancel",True))
        else:
            passed.append(take("03_confirmed",False))
            press("Ctrl+Z")
            time.sleep(1)
            passed.append(take("04_undo",True))
    assert all(passed),passed
except BaseException:
    b.shot("failed")
    print([x for x in d.panels.read() if x[1]>1270 or "Fill" in x[0] or "Sample" in x[0]][:75],flush=True)
    raise
finally:
    if held: d.hand.release()
    b.process.kill()
    b.process.wait()
