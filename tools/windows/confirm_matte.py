"""Only on disposable Windows CI. Physical mouse and keyboard, state from the running app."""
import os, re, sys, json, subprocess, time, traceback
from pathlib import Path
from PIL import ImageGrab
from bae_window import Bae, U, C, W, until
from use_mouse import Mouse, press
from press_keys import Panels
from guides_and_axes import comp_named, result
from change_scale import scale

os.environ["BAE_NATIVE_FLOATING"] = "1"
ROOT=Path(sys.argv[3]).resolve()
ROOT.mkdir(exist_ok=True,parents=True)
new,old=map(os.path.abspath,sys.argv[1:3])
failed=[]
live=[]
SET={"previews.cache_frames_when_idle":False,"startup_repair.enable_home_screen":False}
def check(name, run):
    try:
        run()
        print("PASS",name,flush=True)
    except Exception:
        failed.append(name)
        traceback.print_exc()
        print("FAIL",name,flush=True)
        shot("failed-"+name)
        for d in live:
            try: dump(d,"failed-"+name)
            except Exception: pass

def shot(label):
    if label.endswith("-start") or label.startswith(("undock-","failed-")):return
    # Software presentation on the CI desktop can trail the property readback.
    time.sleep(11)
    ImageGrab.grab().save(ROOT/(label+".png"))

def dump(d,name):
    (ROOT/(name+".txt")).write_text("\n".join(map(str,d.panels.read())),encoding="utf-8")

def mid(r):
    return round((r[0]+r[2])/2), round((r[1]+r[3])/2)

def ready(exe,name,make):
    out=str(ROOT/name)
    b=Bae(exe,out,SET)
    assert until(b.endpoint,90,"endpoint")
    b.prepared()
    b.front()
    d=Mouse(b,os.path.join(out,"view.png"))
    live.append(d)
    d.focus_window=b.window
    out=d.script(make+'"made";')
    assert "made" in out,(name,out[:700])
    d.hand.frame=.24
    d.settle(2)
    d.panels.read()
    d.settle(2)
    return d

def close(d):
    d.bae.process.kill()
    d.bae.process.wait(20)
    live.remove(d)

def matte():
    d=ready(new,"matte",'''var g=app.project.items.addComp("KEYS",480,300,1,8,25);
    for(var i=1;i<=11;i++){var a=g.layers.addShape();a.name="Mask"+i;}
    g.openInViewer();
    for(var i=1;i<=11;i++)g.layer(i).selected=true;''')
    try:
        d.hand.click(d.tab("timeline"))
        d.settle(2)
        if not d.rects("“Mask10” · Track Matte Pick Whip$"):
            press("F4")
            d.settle(3)
        dump(d,"matte-rows")
        print("SELECTED",d.selection()[:1200])
        def count():
            return result(d,comp_named("KEYS")+'''var n=0;
            for(var i=2;i<=11;i++) if(g.layer(i).trackMatteLayer && g.layer(i).trackMatteLayer.index==1)n++;
            [n,g.layer(1).enabled,g.layer(1).hasTrackMatte].join(":");''')

        assert count()=="0:true:false"
        d.hand.go((1210,630))
        d.settle(8)
        shot("before")
        rows=d.rects(r'“Mask(?:10|[1-9])” · Track Matte$')
        assert len(rows)==10, rows
        d.hand.click(d.middle("“Mask10” · Track Matte$"))
        assert until(lambda:d.rects("^1[.] Mask11$"),20,"matte menu")
        d.hand.click(d.middle("^1[.] Mask11$"))
        d.hand.go((1210,630))
        assert until(lambda:not d.rects("^1[.] Mask11$"),30,"closed menu")
        read=count()
        print("DROPDOWN",read)
        assert read=="10:false:false",read
        dump(d,"after")
        from PIL import Image,ImageChops
        before=Image.open(ROOT/"before.png").convert("RGB")
        def labels(img):
            return [img.crop((x+4,y+2,min(x+110,X-14),Y-2)) for x,y,X,Y in rows]
        old=labels(before)
        previous=None
        for elapsed in range(1,46):
            time.sleep(1)
            frame=ImageGrab.grab().convert("RGB")
            now=labels(frame)
            different=[sum(v>32 for v in ImageChops.difference(x,y).convert("L").getdata()) for x,y in zip(now,old)]
            consecutive=previous is not None and all(x.tobytes()==y.tobytes() for x,y in zip(now,previous))
            print("Displayed",elapsed,different,consecutive)
            if elapsed>=3 and min(different)>25 and consecutive:
                frame.save(ROOT/"matte-choice-after.png")
                break
            previous=now
        else:
            frame.save(ROOT/"inspect.png")
            raise AssertionError("Ten changed and stable on-screen labels not observed")
        assert count()=="10:false:false"
    finally:
        close(d)

if __name__=="__main__":
    try:
        matte()
    finally:
        for d in live[:]: close(d)
