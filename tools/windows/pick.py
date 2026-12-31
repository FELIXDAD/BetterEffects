from pathlib import Path
import base64, json, os, sys, ctypes as C, ctypes.wintypes as W
import OpenEXR, numpy as np
from PIL import ImageGrab
from bae_window import Bae, until
from use_mouse import Mouse
exe, out = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve()
out.mkdir(exist_ok=True)
base = out / 'pick0001.exr'
for k in range(2):
    rows = np.zeros((180,320),np.float32)
    ids = rows.copy()
    ids[:, :160] = 1+k*2
    ids[:, 160:] = 2+k*2
    h = {"cryptomatte/1234567/name":"CryptoObject",
         "cryptomatte/1234567/manifest":json.dumps({"left":"3f800000","right":"40000000","secondL":"40400000","secondR":"40800000"})}
    data = {"R": rows, "G": rows, "B": rows, "A": rows+1,
            "CryptoObject00.R":ids, "CryptoObject00.G":rows+1, "CryptoObject00.B":rows, "CryptoObject00.A":rows}
    OpenEXR.File(h,data).write(str(out/f"pick{k+1:04}.exr"))
bae = Bae(str(exe), str(out), {"startup_repair.enable_home_screen":False, "previews.cache_frames_when_idle":False})
class Cursor(C.Structure):
    _fields_ = [('size', W.DWORD), ('flags', W.DWORD), ('cursor', W.HANDLE), ('at',W.POINT)]
def pointer():
    cur=Cursor()
    cur.size=C.sizeof(cur)
    assert C.windll.user32.GetCursorInfo(C.byref(cur))
    print("System cursor", cur.flags, cur.cursor, cur.at.x, cur.at.y, flush=True)
    return cur.cursor
def shot_pointer(name):
    import win32gui, win32ui, win32con
    from PIL import Image
    _,cur,(x,y)=win32gui.GetCursorInfo()
    _,hx,hy,mask,color=win32gui.GetIconInfo(cur)
    dc=win32gui.GetDC(0)
    src=win32ui.CreateDCFromHandle(dc)
    mem=src.CreateCompatibleDC()
    bmp=win32ui.CreateBitmap()
    w,h=ImageGrab.grab().size
    bmp.CreateCompatibleBitmap(src,w,h)
    old=mem.SelectObject(bmp)
    mem.BitBlt((0,0),(w,h),src,(0,0),win32con.SRCCOPY)
    win32gui.DrawIconEx(mem.GetSafeHdc(),x-hx,y-hy,cur,0,0,0,0,win32con.DI_NORMAL)
    Image.frombuffer("RGB",(w,h),bmp.GetBitmapBits(True),"raw","BGRX",0,1).save(out/(name+".png"))
    mem.SelectObject(old)
    mem.DeleteDC()
    src.Detach()
    win32gui.ReleaseDC(0,dc)
    for o in (mask,color,bmp.GetHandle()):
        if o:win32gui.DeleteObject(o)
def color_boxes():
    im=np.asarray(ImageGrab.grab().convert('RGB'))
    r,g,b=im.transpose(2,0,1)
    y,x=np.where((r>218)&(g<24)&(b<24))
    if len(x)<1000:return None
    return tuple((int(np.percentile(x,p)),int(np.median(y))) for p in (25,75))
try:
    assert until(bae.endpoint,75,'MCP')
    bae.prepared()
    bae.front()
    d=Mouse(bae,'')
    print(d.script("""
    var opt=new ImportOptions(new File(%s)); opt.sequence=true;
    var file=app.project.importFile(opt);
    var c=app.project.items.addComp('Picker',320,180,1,1,30);
    c.resolutionFactor=[2,2];
    var l=c.layers.add(file);
    var e=l.property('ADBE Effect Parade').addProperty('Cryptomatte');
    e.property(3).setValue(true); c.openInViewer(); l.selected=true;
    'created '+file.duration;
    """%json.dumps(base.as_posix())))
    try:d.pace()
    except Exception as e:
        print("pace",repr(e))
        d.hand.frame=0.85
    d.settle()
    bae.shot("start")
    fx=json.loads(bae.tool("prim_find",prim_type="Effect"))["matches"][0]["path"]
    def get():
        entry=json.loads(bae.tool("prim_get",path=fx))["attributes"].get("param:0001",{})
        def val(obj):
            if isinstance(obj,dict):
                if obj.get("type")=="bytes":return obj
                for part in obj.values():
                    item=val(part)
                    if item:return item
        return val(entry)
    def objects():
        value=get()
        return json.loads(base64.b64decode(value["value"]))["objects"] if value and value["value"] else []
    sides=until(color_boxes,60,"red selection map")
    assert sides
    print(sides, fx)
    d.hand.go((20,12)); d.settle()
    other=pointer()
    d.hand.go(sides[0]); d.settle()
    eyedropper=pointer()
    assert eyedropper and eyedropper!=other
    try:shot_pointer("eyedropper")
    except Exception as e: print("capture",repr(e))

    def pick(at,code,tag):
        d.hand.click(sides[at])
        d.settle()
        print(tag,objects(),flush=True)
        bae.shot(tag)
        assert objects()==[code]
    pick(0,0x3f800000,'left')
    original=get()
    pick(1,0x40000000,'right')
    print(bae.tool("attr_set",path=fx,attr="param:0001",value=original))
    d.settle()
    assert objects()==[0x3f800000]
    for at in (1,0):
        print(d.script("var c=app.project.activeItem; c.time="+str(at)+"/30; c.layer(1).selected=true; c.time;"))
        d.settle()
        assert until(color_boxes,30,"red selection map")
        if at==1:pick(0,0x40400000,'next-frame')
    pick(1,0x40000000,'back-right')
    print('PASS')
finally:
    bae.shot('last')
    bae.process.terminate()
