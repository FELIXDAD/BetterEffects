"""A selected shape, the Properties swatch and the Tools swatch in the live window."""
import os, sys, time
from pathlib import Path
from PIL import ImageGrab
from bae_window import Bae, until
from use_mouse import Mouse, U, press

out = Path("starts/preview").resolve()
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
    # The 1920x1080 fixture leaves the left side of the solid clear of the picker.
    # Locate the Properties chip once on the original frame, even when UIA exposes
    # only the row label. Reuse its position so another green chip cannot substitute.
    def near(a,b):
        return max(abs(x-y) for x,y in zip(a,b))<=1
    def chip(im):
        if board and near(im.getpixel(mid(board)),(0,255,0)):
            return mid(board)
        for y in range(485,740):
            for x in range(1700,1810):
                if all(near(im.getpixel((x+dx,y+dy)),(0,255,0)) for dx,dy in [(0,0),(-5,0),(5,0),(0,-5),(0,5)]):
                    return x,y
        return None
    samples={}
    point=None
    def take(name, original):
        global point
        for i in range(25):
            time.sleep(.25)
            im=ImageGrab.grab().convert("RGB")
            if point is None: point=chip(im)
            tb=im.getpixel(mid(bar))
            pr=im.getpixel(point) if point else None
            viewer=im.getpixel((600,300))
            expected=samples.get("00_original",(0,255,0)) if original else samples.get("01_held",tb)
            ok=(pr is not None and near(tb,pr) and near(tb,viewer) and near(tb,expected)
                and (original or not near(tb,samples["00_original"])))
            if ok: break
        samples[name]=tb
        print(name,tb,pr,viewer,flush=True)
        im.save(out/(name+".png"))
        return ok
    passed=[take("00_original",True)]
    d.hand.click(mid(bar))
    x,y,r,bt=d.rect("^Color Field$")
    toggle=d.middle("^Preview$", (700,350,1250,720))
    d.hand.click((x+120,y+70))
    passed.append(take("01_held",False))
    d.hand.click(toggle)
    passed.append(take("02_preview_off",True))
    d.hand.click(toggle)
    passed.append(take("03_preview_on",False))
    d.hand.click(toggle)
    d.hand.click(d.middle("^OK$"))
    assert until(lambda:not d.rects("^Color Field$"),15,"dialog dismissed")
    passed.append(take("04_commit_without_preview",False))
    assert all(passed),passed
except BaseException:
    b.shot("failed")
    print([x for x in d.panels.read() if x[1]>1270 or "Fill" in x[0] or "Sample" in x[0]][:75],flush=True)
    raise
finally:
    if held: d.hand.release()
    b.process.kill()
    b.process.wait()
