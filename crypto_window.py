"""Self-generated EXR sequence and a real Selection Mode pick on a hosted Windows desktop."""
import json
from pathlib import Path
import struct
import sys
import time

sys.path.insert(0, "tools/windows")
from bae_window import Bae, click, until
from press_keys import press, Panels
from PIL import ImageGrab

def exr(file):
    # Uncompressed scanlines. The two object IDs are 1.0 and 0.25 as float bits.
    w, h = 640, 360
    def field(name, kind, value):
        return name.encode()+b"\0"+kind.encode()+b"\0"+struct.pack("<i",len(value))+value
    def row(value):
        return struct.pack("<f",value)*w
    planes = {"R":row(0.),"G":row(0.),"B":row(1.),"A":row(1.),
              "CryptoObject00.R":row(1.)[:w*2]+row(.25)[:w*2],
              "CryptoObject00.G":row(1.),"CryptoObject00.B":row(0.),"CryptoObject00.A":row(0.)}
    channels = b"".join(k.encode()+b"\0"+struct.pack("<i4xii",2,1,1) for k in sorted(planes))+b"\0"
    header = struct.pack("<II",20000630,2)+field("channels","chlist",channels)
    header += field("compression","compression",b"\0")
    for name in ("dataWindow","displayWindow"):
        header += field(name,"box2i",struct.pack("<4i",0,0,w-1,h-1))
    header += field("lineOrder","lineOrder",b"\0")
    header += field("pixelAspectRatio","float",struct.pack("<f",1))
    header += field("screenWindowCenter","v2f",struct.pack("<ff",0,0))
    header += field("screenWindowWidth","float",struct.pack("<f",1))
    header += field("cryptomatte/1234567/name","string",b"CryptoObject")
    header += field("cryptomatte/1234567/manifest","string",b'{"Left":"3f800000","Right":"3e800000"}')+b"\0"
    data = b"".join(planes[k] for k in sorted(planes))
    with file.open("xb") as f:
        f.write(header)
        for y in range(h):
            f.write(struct.pack("<Q",len(header)+8*h+(len(data)+8)*y))
        for y in range(h):
            f.write(struct.pack("<ii",y,len(data))+data)

def locate():
    image = ImageGrab.grab().convert("RGB")
    w,h = image.size
    # In Selection Mode the first ID shows as full red. Locate its interior
    # from a thick band in the viewer, away from guides and control handles.
    for y in range(h//4, h//2, 20):
        begin = None
        for x in range(w//5, 4*w//5, 3):
            r,g,b = image.getpixel((x,y))
            if r>=245 and g<=8 and b<=8:
                if begin is None:
                    begin=x
                if x-begin>120:
                    return begin+75,y
            else:
                begin=None

def main():
    root=Path("crypto-shots").resolve()
    root.mkdir(exist_ok=True)
    for i in range(2):
        exr(root/f"pick_{i:04}.exr")
    bae=Bae(str(Path(sys.argv[1]).resolve()),str(root),{"startup_repair.enable_home_screen":False,"previews.cache_frames_when_idle":False})
    def script(source):
        result=bae.tool("script_run",source=source)
        print(result[:420],flush=True)
        return result
    try:
        until(bae.endpoint,60,"endpoint")
        bae.prepared()
        bae.front()
        script("""
var io=new ImportOptions(new File(%s)); io.sequence=true;
var footage=app.project.importFile(io);
var c=app.project.items.addComp("Pick",640,360,1,1,24);
var l=c.layers.add(footage); c.resolutionFactor=[2,2];
var fx=l.property("ADBE Effect Parade").addProperty("Cryptomatte");
fx.property("Selection Mode").setValue(true);
c.openInViewer(); l.selected=true; fx.selected=false;
[l.source.name, c.resolutionFactor, fx.property("Selection Mode").value, l.selected, fx.selected];
"""%json.dumps(str(root/"pick_0000.exr")))
        bae.front()
        press("V")
        at=until(locate,45,None)
        bae.shot("selection")
        assert at,"No red object in Selection Mode"
        def effect():
            all_fx=json.loads(bae.tool("prim_find",prim_type="Effect"))["matches"]
            return bae.tool("prim_get",path=all_fx[0]["path"])
        before=effect()
        click(*at)
        after=until(lambda: (v if (v:=effect())!=before else None),12,None)
        bae.shot("picked")
        (root/"result.txt").write_text(f"at={at}\n{before}\n{after}\n"+str([n for n,*_ in Panels(bae.window).read() if "ms" in n or "Left" in n]),encoding="utf-8")
        assert after,"Click did not change the effect"
        script('var fx=app.project.activeItem.layer(1).property("ADBE Effect Parade").property(1);fx.property("Output").setValue(4);fx.property("Selection Mode").setValue(false);"matte";')
        def white():
            rgb=ImageGrab.grab().convert("RGB").getpixel(at)
            if min(rgb)>235: return rgb
        changed=until(white,20,None)
        time.sleep(1)
        bae.shot("matte")
        assert changed,"Selected object did not turn white"
    finally:
        bae.shot("last")
        bae.process.kill()
        bae.process.wait()
        bae.log.close()

if __name__=="__main__":
    main()
