"""Exercise an unmodified BAE desktop in an isolated Actions profile."""
import ctypes as C
from ctypes import wintypes as W
import io, json, os, re, sys, time, traceback, zipfile
from pathlib import Path
assert os.environ.get("GITHUB_ACTIONS")=="true" and sys.platform=="win32"
from PIL import Image, ImageGrab, ImageDraw
from blake3 import blake3
from seal_ui import Desktop, wait, mid
from seal_dialogs import click_menu
from seal_014 import resolution
from change_scale import scale
from panel_checks import unsigned
from extension_pages import make, where
from bae_window import U
from press_keys import Panels

EXE=Path(sys.argv[1]).resolve()
BASE=Path("result").resolve()
BASE.mkdir(exist_ok=True)
if scale()!=100: scale(100)
time.sleep(2)
screen=ImageGrab.grab().size
print("DISPLAY",screen,scale(),U.GetSystemMetrics(80),"monitors",flush=True)
errors=[]
assert scale()==100
def start(tag, size, actor=False, web=False):
    out=BASE/tag
    out.mkdir()
    desk=Desktop(EXE,out)
    values={"appearance.language":"en","appearance.interface_size":str(size),"appearance.color_theme":"darkest","appearance.skin":"adobe",
            "appearance.floating_panels_are_windows":False,"memory_cpu.performance_level_asked":True,
            "updates.check_automatically":False,"updates.install_automatically":False,"startup_repair.enable_home_screen":False,
            "previews.cache_frames_when_idle":False,"memory_cpu.performance_level":"high"}
    (desk.home/"config/preferences.json").write_text(json.dumps({"kind":"bae-preferences","version":1,"data":values}))
    return desk

def prefs(desk):
    return json.loads((desk.home/"config/preferences.json").read_text())["data"]
def capture(desk,name):
    time.sleep(1.0)
    ImageGrab.grab().save(desk.out/(name+".png"))
    rows=desk.rows()
    (desk.out/(name+".json")).write_text(json.dumps(rows,ensure_ascii=False),encoding="utf-8")
    print("CAPTURE",name,[(label,r) for label,*r in rows if re.search(r"Panel Menu|^OK$|^Cancel$|^Interface Size|Teams|Follow System",label)][:16],flush=True)

def check(desk,name,fn):
    try:
        fn()
    except Exception as exc:
        traceback.print_exc()
        errors.append(name+" "+str(exc)[:160])
        ImageGrab.grab().save(desk.out/("error-"+name+".png"))
        try:
            print("Visible",[row[0] for row in desk.rows()][-60:],flush=True)
            desk.key("Esc")
            desk.key("Esc")
            desk.app.front()
        except Exception:pass

def comp(desk):
    desk.open()
    assert desk.app.scale()==1
    print("PROJECT",desk.js("""
    var c=app.project.items.addComp("Interface",320,180,1,6,25);
    c.openInViewer();
    var base=c.layers.addSolid([0.04,0.12,0.23],"Backdrop",320,180,1);
    var mark=c.layers.addSolid([0.04,0.6,0.7],"Band",224,52,1);
    for (var i=0;i<8;i++){
        var tick=c.layers.addSolid([1,1,1],"Pixel "+i,1,40,1);
        tick.position.setValue([30.5+i*2,90]);
    }
    var l=c.layers.addSolid([1,0.6,0.1],"Accent",72,72,1);
    var fx=l.property("ADBE Effect Parade");
    fx.addProperty("ADBE Fill");
    fx.addProperty("ADBE Gaussian Blur 2");
    fx.addProperty("ADBE Tint");
    fx.addProperty("ADBE Drop Shadow");
    for(var j=1;j<=c.numLayers;j++) c.layer(j).selected=(j==1);
    fx.numProperties;"""),flush=True)
    time.sleep(2)
    tabs=desk.find('^Timeline .*Panel Menu')
    if tabs:desk.click((tabs[0][0]-12,mid(tabs[0])[1]))
    desk.key('E')
    desk.key('F3')
    time.sleep(1.8)
    tabs=desk.find('^Composition .*Panel Menu')
    if tabs:
        desk.click((tabs[0][0]-18,mid(tabs[0])[1]))
        desk.key('/')
    time.sleep(1.3)

def appearance(desk,level):
    click_menu(desk,"Edit/Preferences/Appearance...")
    box=desk.box("^OK$")
    capture(desk,"preferences-"+str(level))
    assert desk.find("^Interface Size:?$"), "interface label missing"
    desk.tap("^OK$")
    time.sleep(1)
    return box[3]-box[1]

def bounds(hwnd):
    raw=W.RECT()
    vis=W.RECT()
    assert U.GetWindowRect(hwnd,C.byref(raw))
    result=C.windll.dwmapi.DwmGetWindowAttribute(W.HWND(hwnd),9,C.byref(vis),C.sizeof(vis))
    if result!=0 or vis.right<=vis.left:vis=raw
    return tuple((r.left,r.top,r.right,r.bottom) for r in [raw,vis])

def position(hwnd,x,y,w,h):
    for i in range(2):
        a,b=bounds(hwnd)
        dx,dy=b[0]-a[0],b[1]-a[1]
        assert U.SetWindowPos(W.HWND(hwnd),None,x-dx,y-dy,w+dx+a[2]-b[2],h+dy+a[3]-b[3],0x440)
        time.sleep(1.6)
        if bounds(hwnd)[1]==(x,y,x+w,y+h):break
    print("POSITION",bounds(hwnd),flush=True)

def save_window(desk,path):
    import subprocess
    hwnd=desk.app.window
    try:
        # Keep the capture worker's COM context separate from accessibility.
        subprocess.run([sys.executable,"-c",'''
import sys,time
from windows_capture import WindowsCapture
cap=WindowsCapture(cursor_capture=False,window_hwnd=int(sys.argv[1]))
@cap.event
def on_frame_arrived(frame,capture_control):
    frame.save_as_image(sys.argv[2])
    capture_control.stop()
@cap.event
def on_closed():
    pass
control=cap.start_free_threaded()
for i in range(120):
    if control.is_finished(): break
    time.sleep(0.1)
if not control.is_finished():control.stop()
''',str(hwnd),str(path)],check=True,timeout=19)
        with Image.open(path) as pic:
            if pic.size==(2560,1440) and pic.getpixel((800,430))[:3]!=(0,0,0):
                return
            print("WGC",pic.size,pic.getpixel((800,430)),flush=True)
    except Exception: traceback.print_exc()
    raw,vis=bounds(hwnd)
    im=ImageGrab.grab(window=hwnd)
    print("PRINT WINDOW",im.size,raw,vis,flush=True)
    if im.size==(raw[2]-raw[0],raw[3]-raw[1]):
        im=im.crop((vis[0]-raw[0],vis[1]-raw[1],vis[2]-raw[0],vis[3]-raw[1]))
    fallback=path.with_name("print-"+path.name)
    im.save(fallback)
    assert im.size==(2560,1440)
    assert sum(im.getpixel((800,430))[:3])>10

def wide(desk,level):
    hwnd=desk.app.window
    try:
        U.ShowWindow(hwnd,9)
        time.sleep(1.3)
        position(hwnd,0,0,2560,1440)
        desk.key("/")
        time.sleep(2)
        def snap(tag):
            save_window(desk,desk.out/(tag+".png"))
            entries=desk.rows()
            print("WIDE",tag,[r for r in entries if re.search(r"^\d+%$|Magnification|^.+ · Panel Menu$|^Reset$",r[0])][:18],flush=True)
            (desk.out/(tag+".json")).write_text(json.dumps(entries,ensure_ascii=False),encoding="utf-8")
        snap("wide-"+str(level))
        if level==100:
            for value in [200,400]:
                desk.key(".")
                time.sleep(1.6)
                snap("wide-view"+str(value))
            desk.key("/")
    finally:
        U.ShowWindow(hwnd,3)
        time.sleep(2.1)

def check_market(desk):
    click_menu(desk,"Window/Plug-in Market")
    time.sleep(5)
    capture(desk,"market-150")
    hwnd=desk.d.floating()[0]
    work=W.RECT()
    assert U.SystemParametersInfoW(48,0,C.byref(work),0)
    area=(work.left,work.top,work.right,work.bottom)
    print("WORK AREA",area,"MARKET",bounds(hwnd),flush=True)
    def inside(r):
        return r[0]>=area[0] and r[1]>=area[1] and r[2]<=area[2] and r[3]<=area[3]
    if not inside(bounds(hwnd)[1]):errors.append("market beyond work area")
    position(hwnd,area[0],area[1]+35,480,460)
    time.sleep(2)
    reference=bounds(hwnd)[1]
    result=[reference]
    for i in range(4):
        if i:
            desk.stop(graceful=True)
            time.sleep(1.2)
            desk.open()
            time.sleep(3)
            wins=desk.d.floating()
            if not wins:
                print("Restore via menu",flush=True)
                click_menu(desk,"Window/Plug-in Market")
                time.sleep(3)
                wins=desk.d.floating()
            hwnd=wins[0]
            result.append(bounds(hwnd)[1])
        print("LEFT",i,bounds(hwnd),flush=True)
        ImageGrab.grab().save(desk.out/("flush-"+str(i)+".png"))
    if any(v[:2]!=reference[:2] for v in result):
        errors.append("left edge drift "+str(result))
    l,t,r,b=bounds(hwnd)[1]
    start=(l+90,t+10)
    delta=area[2]-(l+r)//2
    desk.drag(start,(start[0]+delta,start[1]+10))
    released=bounds(hwnd)[1]
    ImageGrab.grab().save(desk.out/"manual-release.png")
    time.sleep(2.5)
    settled=bounds(hwnd)[1]
    ImageGrab.grab().save(desk.out/"manual-rest.png")
    print("MANUAL RELEASE",released,"SETTLED",settled,flush=True)
    (desk.out/"frames.json").write_text(json.dumps(dict(area=area,opens=result,released=released,settled=settled)))
    assert released==settled and abs((settled[0]+settled[2])//2-area[2])<20

for level in [100,125,150]:
    desk=start("ui-"+str(level),level)
    try:
        comp(desk)
        capture(desk,"desktop-"+str(level))
        check(desk,"wide",lambda:wide(desk,level))
        if level==150:
            check(desk,"market",lambda:check_market(desk))
    finally:desk.stop()
print("ISSUES",errors,flush=True)
if errors: sys.exit(1)
