"""Measured controls in a clean Windows desktop with generated artwork."""
from pathlib import Path
import os, re, sys, time, traceback
from bae_window import Bae, until
from press_keys import press
from use_mouse import Mouse

exe,out=[Path(x).resolve() for x in sys.argv[1:3]]
out.mkdir(parents=True,exist_ok=True)
os.environ["HOME"]=str(out)
app=Bae(str(exe),str(out),{"appearance.language":"en","startup_repair.enable_home_screen":False,"previews.cache_frames_when_idle":False})
scene="""
var c=app.project.items.addComp("Switches",500,280,1,6,25);
var m=c.layers.addSolid([0.3,0.5,0.55],"Matte",500,280,1,6);
c.markerProperty.setValueAtTime(2,new MarkerValue("Opening"));
var l=c.layers.addSolid([0.7,0.5,0.2],"Title",320,200,1,6);
l.marker.setValueAtTime(1,new MarkerValue("Title card"));
var types=["ADBE Tint","ADBE Fill","ADBE Invert"];
for(var i=0;i<types.length;i++) l.property("Effects").addProperty(types[i]);
c.openInViewer();m.selected=false;l.selected=true;"ready";
"""
def js(script):
    result=mouse.script(script)
    print("script",result[:100],result[-190:])
    return result
def shot(name):
    time.sleep(2.5)
    app.shot(name)
try:
    assert until(app.endpoint,90,"endpoint")
    app.prepared()
    app.front()
    mouse=Mouse(app,"")
    mouse.pace()
    js(scene)
    shot("2d")
    mouse.hand.click(mouse.middle("^Orbit Around Cursor Tool"))
    press("1")
    js("String(app.project.toolType);")
    h=mouse.rect("^Timeline Columns$")
    print("header",h)
    mouse.hand.go((h[0]+7,(h[1]+h[3])/2))
    time.sleep(1)
    shot("tip")
    mouse.hand.go((930,341))
    press("F3")
    time.sleep(3)
    print("fx tabs", [row for row in mouse.panels.read() if "Effect" in row[0]][:30])
    fx=mouse.rects(r" · Effect$",(0,110,400,700))
    if not fx:
        press("F3")
        time.sleep(3)
        fx=mouse.rects(r" · Effect$",(0,110,400,700))
    shot("effects")
    if len(fx)>=3:
        read='var e=app.project.activeItem.layer(1).property("Effects");String([e(1).enabled,e(2).enabled,e(3).enabled]);'
        js(read)
        def mid(r):return ((r[0]+r[2])/2,(r[1]+r[3])/2)
        mouse.hand.drag(mid(fx[0]),mid(fx[2]),hold=1.5)
        shot("swept")
        js(read)
        press("Ctrl+Z")
        time.sleep(2)
        js(read)
    mouse.hand.click(mouse.layer("Title"))
    press("F4")
    shot("no-matte")
    js("var c=app.project.activeItem;c.layer(1).setTrackMatte(c.layer(2),TrackMatteType.LUMA_INVERTED);'luma';")
    shot("inverted-luma")
    js("app.project.activeItem.layer(1).threeDLayer=true; '3d';")
    time.sleep(3)
    mouse.hand.click(mouse.middle("^Orbit Around Cursor Tool"))
    shot("3d")
    js("String(app.project.toolType);")
    press("V")
    js("""var w=new Window("palette","Controls");w.add("customButton",[0,0,120,28],"Custom");
var t=w.add("tabbedpanel"); var a=t.add("tab",undefined,"One"); a.add("statictext",undefined,"One");
var b=t.add("tab",undefined,"Two"); b.add("statictext",undefined,"Two longer");
w.add("scrollbar",[0,0,16,85],20,0,100); w.show();""")
    shot("controls")
except Exception:
    app.shot("failure")
    traceback.print_exc()
    raise
finally:
    app.process.kill()
    app.process.wait()
    app.log.close()
