"""Measure the actual screen with a white card on black at the runner's desktop."""
import os
from pathlib import Path
import sys
import time
from PIL import ImageGrab
from bae_window import Bae, until
from use_mouse import Mouse

scene = """
var c=app.project.items.addComp("Pins",640,360,1,4,25);
c.layers.addSolid([0,0,0],"Black",640,360,1);
var l=c.layers.addSolid([1,1,1],"Card",280,250,1);
c.openInViewer(); l.selected = true; "made";
"""
read = """
var c = app.project.activeItem, l = c.layer(1), pins=l.effect(1).arap.mesh(1).deform, xs=[], names=[];
for (var i=1;i<=pins.numProperties;++i) xs.push(Math.round(pins(i).position.value[0]));
var sel=c.selectedProperties;
for (var j=0;j<sel.length;++j) names.push(sel[j].propertyDepth+":"+sel[j].matchName);
"count="+pins.numProperties+" order="+(xs[0]>xs[1] && xs[1]>xs[2])+" "+names.join();
"""
def card():
    im=ImageGrab.grab().convert("RGB")
    w,h=im.size
    for y in range(h*24//100, h*45//100, 8):
        begin=None
        for x in range(w*23//100, w*76//100):
            if min(im.getpixel((x,y)))>=245:
                if begin is None:
                    begin=x
            else:
                if begin and x-begin>w*.09:
                    cx=(x+begin)//2+20
                    top=bottom=y
                    while top and min(im.getpixel((cx,top-1)))>=245:
                        top-=1
                    while bottom+1<h and min(im.getpixel((cx,bottom+1)))>=245:
                        bottom+=1
                    if bottom-top>h*.09:
                        return (begin+x)//2,(top+bottom)//2
                begin=None
    return None

exe,out=os.path.abspath(sys.argv[1]),Path(sys.argv[2])
out.mkdir(parents=True,exist_ok=True)
bae=Bae(exe,str(out),{"startup_repair.enable_home_screen":False,"appearance.language":"en",
                   "previews.cache_frames_when_idle":False,"appearance.show_tool_tips":False})
try:
    until(bae.endpoint,90,"endpoint")
    bae.prepared()
    bae.front()
    d=Mouse(bae,"")
    assert "made" in d.script(scene)
    d.settle()
    bae.shot("card")
    x,y=until(card,20,"white card visible")
    d.hand.click(d.middle("^Puppet Position Pin Tool"))
    d.settle()
    for dx,dy in ((-60,48),(0,0),(60,-48)):
        d.hand.click((x+dx,y+dy))
        d.settle()
    d.hand.go((x+145,y+80))
    d.settle()
    bae.shot("three")
    report=d.script(read)
    print("Selected",report[:720],flush=True)
    assert "count=3" in report
    if out.name=="new":
        assert "order=true" in report and "5:ADBE FreePin3 Mesh Atom" in report and "7:ADBE FreePin3 PosPin Atom" in report
        d.hand.go((x+69,y-48))
        d.hand.press()
        d.hand.go((x+69,y-14))
        d.hand.release()
        d.hand.go((x+140,y+90))
        d.settle()
        bae.shot("grab")
        after=d.script(read)
        print("At nine",after[:720],flush=True)
        assert "count=3" in after
        rows=d.script('var rows=bae.menuCommands(),r;for(var i=0;i<rows.length;i++) if(rows[i].name==="Copy")r=rows[i];"listed="+rows.length+" "+JSON.stringify(r);')
        print("Menu",rows[:450],flush=True)
        assert "listed=" in rows and "shortcut" in rows
finally:
    bae.process.kill()
    bae.process.wait(20)
