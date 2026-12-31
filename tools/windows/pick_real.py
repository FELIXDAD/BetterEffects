"""Pick text and shape guide layers in a real Composition viewer."""
import os,sys,time
from pathlib import Path
from bae_window import Bae, until
from use_mouse import Mouse
from PIL import ImageGrab

exe,out=[Path(x).resolve() for x in sys.argv[1:3]]
out.mkdir(parents=True,exist_ok=True)
os.environ["HOME"]=str(out)
app=Bae(str(exe),str(out),{"appearance.language":"en","startup_repair.enable_home_screen":False,"previews.cache_frames_when_idle":False})
try:
    assert until(app.endpoint,90,"endpoint")
    app.prepared()
    app.front()
    mouse=Mouse(app,"")
    mouse.hand.frame=0.25
    print(mouse.script("""var c=app.project.items.addComp("Scene",600,360,1,1,25);
    var s=c.layers.addShape(), root=s.property("ADBE Root Vectors Group"),g=root.addProperty("ADBE Vector Group");
    var v=g.property("ADBE Vectors Group");v.addProperty("ADBE Vector Shape - Rect").property("ADBE Vector Rect Size").setValue([170,140]);
    v.addProperty("ADBE Vector Graphic - Fill").property("ADBE Vector Fill Color").setValue([0,1,0,1]);
    s.transform.position.setValue([140,165]);s.guideLayer=true;s.name="ShapeGuide";
    var t=c.layers.addText("HI"),p=t.property("Source Text"),doc=p.value;
    doc.fillColor=[1,0,0];doc.fontSize=140;p.setValue(doc);
    t.transform.position.setValue([330,230]);t.guideLayer=true;t.name="TypeGuide";
    c.openInViewer();s.selected=false;t.selected=false;"ready";""")[-180:])
    mouse.settle()
    for name,color in [("ShapeGuide",1),("TypeGuide",0)]:
        mouse.hand.go((210,305))
        time.sleep(2)
        pic=ImageGrab.grab().convert("RGB")
        candidates=[(x,y) for y in range(130,660,3) for x in range(410,1410,3) if pic.getpixel((x,y))[color]>220 and max(pic.getpixel((x,y))[1-color],pic.getpixel((x,y))[2])<45]
        assert len(candidates)>50, (name,len(candidates))
        point=candidates[len(candidates)//2]
        print(name,len(candidates),point)
        mouse.hand.click(point)
        mouse.settle()
        answer=mouse.script("""var a=app.project.activeItem.selectedLayers; a.length===1 ? a[0].name+"="+a[0].guideLayer : "count="+a.length;""")
        print(answer[-250:])
        assert name+"=true" in answer
        for pos in ((455,60),(236,65),(215,305)):
            mouse.hand.go(pos)
            time.sleep(.65)
        mouse.settle()
        app.shot(name)
except Exception:
    app.shot("problem")
    raise
finally:
    app.process.kill()
    app.process.wait(timeout=20)
    app.log.close()
