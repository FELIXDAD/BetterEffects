"""Only on disposable Actions desktops. Verify actual key hits and photograph owner controls."""
import os
from pathlib import Path
import sys
import time
from seal_ui import Desktop, mid

def read(w):
    names=w.js('var c=app.project.activeItem,a=c.selectedLayers,p=c.selectedProperties;[a.length,a.length?a[0].name:"",p.length,p.length?p[p.length-1].selectedKeys.length:0].join("|");')
    print("Selected",names)
    return names

def hit(w, pattern, shot):
    box=w.box(pattern)
    w.click((box[0]+120, (box[1]+box[3])//2))
    assert read(w).startswith("0|")
    time.sleep(1)
    w.shot(shot+"-empty")
    w.tap(pattern)
    chosen=read(w)
    assert chosen.startswith("1|Field|") and chosen.endswith("|1"), chosen
    time.sleep(2)
    w.shot(shot+"-key")

if __name__=="__main__":
    assert os.getenv("GITHUB_ACTIONS")=="true"
    w=Desktop(Path(sys.argv[1]).resolve(), Path("shots").resolve())
    try:
        w.open()
        print(w.js("""
var c=app.project.items.addComp("Keys",640,360,1,10,30);
var l=c.layers.addSolid([.09,.21,.33],"Field",640,360,1,10);
var m=l.property("Masks").addProperty("ADBE Mask Atom"); var s=new Shape();
s.vertices=[[120,150],[275,65],[480,200],[300,300]];
s.inTangents=[[0,0],[0,0],[-60,-130],[0,0]];
s.outTangents=[[20,-80],[0,0],[0,0],[0,0]];s.closed=true;
var p=m.property("ADBE Mask Shape");
p.setValueAtTime(1,s);s.vertices=[[200,190],[275,65],[480,200],[300,250]];p.setValueAtTime(7,s);
m.property("ADBE Mask Feather").setValueAtTime(1,[6,6]);
var pos=l.property("Transform").property("Position");
pos.setValueAtTime(1,[320,180]);pos.setValueAtTime(7,[400,110]);
c.openInViewer();c.time=1;"ready";"""))
        layer="^Layer [0-9]+ “Field”$"
        w.tap(layer)
        w.key("M")
        mask="Field.*Mask Path · Keyframe · "
        hit(w,mask,"mask-m")
        w.tap(layer)
        w.key("U")
        feather="Field.*Mask Feather · Keyframe · "
        if not w.find(feather):
            time.sleep(1)
            w.key("U")
        hit(w,mask,"mask-u")
        hit(w,feather,"feather-u")
        hit(w,"Field.*Position · Keyframe · ","position-u")
    except Exception:
        if w.app:
            w.shot("failed")
            print("Timeline", [row for row in w.rows() if "Field" in row[0]][:60])
        raise
    finally:
        w.stop()
