"""Black/white controls on a throwaway Windows runner."""
import os, re, sys, time, traceback
from pathlib import Path
from PIL import ImageGrab
from bae_window import Bae, until, write
from press_keys import press
from use_mouse import Mouse

scene = """
var c=app.project.items.addComp("Black White",600,360,1,1,25);
c.layers.addSolid([0.3,0.5,0.55],"Background",600,360,1,1);
var l=c.layers.addShape(), g=l.property("Contents").addProperty("ADBE Vector Group").property("Contents");
g.addProperty("ADBE Vector Shape - Rect").property("Size").setValue([300,200]);
var line=g.addProperty("ADBE Vector Graphic - Stroke");
line.property("Color").setValue([0,0,1]);line.property("Stroke Width").setValue(32);
g.addProperty("ADBE Vector Graphic - Fill").property("Color").setValue([1,0,0]);
l.property("Transform").property("Position").setValue([300,180]);
c.openInViewer(); c.layer(2).selected=false; l.selected=true; "ready";
"""
text_scene = """
var c=app.project.items.addComp("Type",600,360,1,1,25);
c.layers.addSolid([0.3,0.5,0.55],"Background",600,360,1,1);
var t=c.layers.addText("HI"), p=t.property("Source Text"), doc=p.value;
doc.fillColor=[1,0,0]; doc.fontSize=170; doc.applyStroke=true;doc.strokeColor=[0,0,1];doc.strokeWidth=10;p.setValue(doc);
t.property("Transform").property("Position").setValue([185,235]);
c.openInViewer();c.layer(2).selected=false;t.selected=true;"ready";
"""
exe, output=map(lambda s:Path(s).resolve(),sys.argv[1:3])
output.mkdir(parents=True,exist_ok=True)
os.environ["HOME"]=str(output)
app=Bae(str(exe),str(output),{"appearance.language":"en","appearance.color_theme":"light","startup_repair.enable_home_screen":False,"previews.cache_frames_when_idle":False})
def controls(section, what):
    suffix = " \\(Click to " if section=="character" else "$"
    found = mouse.rects("^"+what+" Color"+suffix)
    return [r for r in found if (r[1]<83)==(section=="toolbar") and 10<=r[2]-r[0]<=55]

def check(section, what, value):
    name=f"{section}-{what}-{value}"
    rects=until(lambda:controls(section,what),6,None)
    assert rects, [x for x in mouse.panels.read() if "Color" in x[0] or x[0] in ["Fill","Stroke","Properties","Character"]]
    x,y,x1,y1=max(rects,key=lambda r:r[0]) if section=="properties" else rects[0]
    at=(x+5,y+5) if what=="Fill" else (x1-3,y1-6)
    if section=="properties":
        at=((x+x1)//2,(y+y1)//2)
    mouse.hand.click(at)
    mouse.settle()
    if section=="character" and not mouse.rects("^Hex Color$"):
        mouse.hand.click(at)
        mouse.settle()
    mouse.hand.click(mouse.middle("^Hex Color$"))
    press("Ctrl+A")
    time.sleep(.45)
    write(value)
    time.sleep(.55)
    press("Tab")
    time.sleep(.5)
    mouse.hand.click(mouse.middle("^OK$"))
    mouse.hand.go((225,240))
    mouse.settle()
    assert not mouse.rects("^Hex Color$")
    time.sleep(3.2)
    app.shot(name)
    pic=ImageGrab.grab().convert("RGB")
    area=pic.crop((600,210,1330,618))
    target=(int(value[:2],16),)*3
    count=sum(1 for c in area.getdata() if max(abs(a-b) for a,b in zip(c,target))<=3)
    print(name, "swatch",pic.getpixel(at),"at",at,"viewer pixels",count,"expected",target,flush=True)
try:
    assert until(app.endpoint,90,"endpoint")
    app.prepared()
    app.front()
    mouse=Mouse(app,"")
    mouse.pace()
    print(mouse.script(scene)[:160])
    mouse.settle()
    app.shot("initial")
    for section in ["toolbar","properties","character"]:
        if section=="properties":
            area=(1610,140,1910,700)
            if not mouse.rects("^Group 1$",area):
                mouse.hand.click(mouse.middle("^Properties",area))
                mouse.settle()
            mouse.hand.click(mouse.middle("^Group 1$",area))
            mouse.settle()
            time.sleep(2)
            print("property controls", [x for x in mouse.panels.read() if x[1]>1610 and x[2]<740][:55])
        if section=="character":
            print(mouse.script(text_scene)[:160])
            mouse.settle()
            if not controls(section,"Fill"):
                press("Ctrl+6")
                mouse.settle()
        time.sleep(2)
        app.shot(section)
        for what in ["Fill","Stroke"]:
            for color in ["000000","ffffff"]:
                try: check(section,what,color)
                except Exception:
                    app.shot(section+"-"+what+"-problem")
                    traceback.print_exc()
                    press("Esc")
                    mouse.settle()
                    break
finally:
    app.process.kill()
    app.process.wait(timeout=20)
