"""Two mesh controls in the actual Windows toolbar, generated geometry only."""
import os, sys, time
from pathlib import Path
from bae_window import Bae, until
from use_mouse import Mouse

exe,out=(Path(p).resolve() for p in sys.argv[1:3])
out.mkdir(parents=True,exist_ok=True)
os.environ["HOME"]=str(out)
app=Bae(str(exe),str(out),{"appearance.language":"en","startup_repair.enable_home_screen":False,"previews.cache_frames_when_idle":False})
scene="""
var c=app.project.items.addComp("Square",600,360,1,6,25);
var l=c.layers.addSolid([0.3,0.6,0.8],"Square",200,200,1,6);
l.property("Transform").property("Position").setValue([300,180]);
c.openInViewer();l.selected=true;
var e=l.property("ADBE Effect Parade").addProperty("ADBE FreePin3");
var meshes=e.property("ADBE FreePin3 ARAP Group").property("ADBE FreePin3 Mesh Group");
var m=meshes.addProperty("ADBE FreePin3 Mesh Atom");
var pins=m.property("ADBE FreePin3 PosPins");
pins.addProperty("ADBE FreePin3 PosPin Atom").property("ADBE FreePin3 PosPin Position").setValue([100,100]);
"ready";
"""
read="""
var l=app.project.activeItem.layer(1),e=l.property("Effects").property(1);
var m=e.property("ADBE FreePin3 ARAP Group").property("ADBE FreePin3 Mesh Group").property(1);
"""
def run(script):
    result=mouse.script(script)
    print(result[-380:],flush=True)
    return result
try:
    assert until(app.endpoint,90,"endpoint")
    app.prepared()
    app.front()
    mouse=Mouse(app,"")
    run(scene)
    time.sleep(3)
    mouse.hand.click(mouse.middle("^Puppet Position Pin Tool", (0,40,910,80)))
    time.sleep(3)
    if mouse.rects("^Show$",(600,40,1650,80)):
        mouse.hand.click(mouse.middle("^Show$",(600,40,1650,80)))
    mouse.hand.go((250,236))
    failed=[]
    for name,change,expect,label in [
        ("start","","2,10,50","Density"),
        ("advanced","m.property(3).setValue(12);","2,12,50","Density"),
        ("legacy","e.property(1).setValue(1);","1,12,50","Triangles"),
        ("more","m.property(2).setValue(100);","1,12,100","Triangles"),
        ("again","e.property(1).setValue(2);","2,12,100","Density")]:
        result=run(read+change+"String([e.property(1).value,m.property(3).value,m.property(2).value]);")
        time.sleep(3.2)
        app.shot(name)
        buttons=[r for r in mouse.panels.read() if 40<=r[2]<=80 and 670<=r[1]<=1460]
        print(name,buttons[:24],flush=True)
        if expect not in result or not any(label in row[0] for row in buttons):
            failed.append(name)
    assert not failed, failed
finally:
    app.process.kill()
    app.process.wait()
    app.log.close()
