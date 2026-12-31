"""Properties text stroke controls on a throwaway Windows runner."""
import os, re, sys, time, traceback
from pathlib import Path
from PIL import ImageGrab
from bae_window import Bae, until, write
from press_keys import press
from use_mouse import Mouse

text_scene = """
var c=app.project.items.addComp("Type",600,360,1,1,25);
c.layers.addSolid([0.3,0.5,0.55],"Background",600,360,1,1);
var t=c.layers.addText("HI"), p=t.property("Source Text"), doc=p.value;
doc.fillColor=[1,0,0]; doc.fontSize=170; doc.applyStroke=true;doc.strokeColor=[0,0,1];doc.strokeWidth=6;doc.strokeOverFill=false;p.setValue(doc);
t.property("Transform").property("Position").setValue([185,235]);
c.openInViewer();c.layer(2).selected=false;t.selected=true;"ready";
"""
exe, output=map(lambda s:Path(s).resolve(),sys.argv[1:3])
output.mkdir(parents=True,exist_ok=True)
os.environ["HOME"]=str(output)
app=Bae(str(exe),str(output),{"appearance.language":"zh-CN","appearance.color_theme":"dark","startup_repair.enable_home_screen":False,"previews.cache_frames_when_idle":False})

area=(1450,100,1918,940)
def at(pattern):
    return mouse.middle(pattern, area)
def click(point):
    mouse.hand.click(point)
    mouse.settle()
def state(name,expected):
    mouse.hand.go((230,260))
    time.sleep(2)
    result=mouse.script("""var d=app.project.activeItem.layer(1).property("Source Text").value;
    String([d.applyStroke,d.strokeWidth,d.strokeOverFill,d.lineJoinType,d.applyStroke?d.strokeColor.join("-"):"off"]);""")
    print(name,result[-250:],flush=True)
    assert expected in result,expected
    for pos in ((455,60),(236,65),(215,305)):
        mouse.hand.go(pos)
        time.sleep(.65)
    mouse.settle()
    app.shot(name)
def set_value(value):
    press('Ctrl+A')
    time.sleep(.5)
    write(value)
    time.sleep(.5)
    press('Enter')
    mouse.settle()
try:
    assert until(app.endpoint,90,"endpoint")
    app.prepared()
    app.front()
    mouse=Mouse(app,"")
    mouse.hand.frame=0.25
    time.sleep(2)
    print(mouse.script(text_scene)[:180])
    mouse.settle()
    if not mouse.rects("^设置描边宽度",area):
        click(at("^属性"))
    print([x for x in mouse.panels.read() if x[1]>1450 and 160<x[2]<880][:55])
    state("initial","true,6,false")
    click(at("^设置描边宽度"))
    set_value("7.5")
    state("width","true,7.5,false")
    click(at("^圆角"))
    state("join","true,7.5,false,11813")
    click(at("^填充和描边"))
    time.sleep(2)
    app.shot("order")
    click(mouse.middle("^在填充上描边$"))
    state("over","true,7.5,true,11813")
    press("Ctrl+Z")
    mouse.settle()
    state("undo","true,7.5,false,11813")
    def stroke(swatch):
        rects=mouse.rects("^描边$",area)
        print("stroke controls",rects)
        r=sorted(rects,key=lambda r:r[0])[int(swatch)]
        click(((r[0]+r[2])/2,(r[1]+r[3])/2))
    stroke(True)
    click(mouse.middle("^十六进制颜色$"))
    press("Ctrl+A")
    time.sleep(.5)
    write("00ff00")
    time.sleep(.5)
    press("Tab")
    time.sleep(.6)
    click(mouse.middle("^确定$"))
    state("green","true,7.5,false,11813,0-1-0")
    stroke(False)
    state("off","false,7.5,false,11813")
    assert not mouse.rects("^设置描边宽度",area)
    stroke(False)
    state("on","true,7.5,false,11813,0-1-0")
except Exception:
    print([x for x in mouse.panels.read() if x[1]>1450 and 160<x[2]<900][:60])
    app.shot("problem")
    raise
finally:
    app.process.kill()
    app.process.wait(timeout=20)
    app.log.close()
