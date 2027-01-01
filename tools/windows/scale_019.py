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
resolution(2560,1440)
if scale()!=100: scale(100)
time.sleep(2)
screen=ImageGrab.grab().size
print("DISPLAY",screen,scale(),U.GetSystemMetrics(80),"monitors",flush=True)
errors=[]
if screen!=(2560,1440) or scale()!=100: errors.append("desktop resolution")
def sample_actor(desk, data):
    # A self-contained, original moving pointer fixture.
    name="actors/signal.png"
    img=Image.new("RGBA",(64,64))
    draw=ImageDraw.Draw(img)
    draw.rounded_rectangle((5,11,59,53),17,fill="#54ddbe",outline="#002937",width=3)
    draw.rounded_rectangle((11,18,53,43),11,fill="#102538")
    for x in [21,38]:draw.ellipse((x,25,x+6,35),fill="#dbffff")
    draw.line((32,11,32,5),fill="#54ddbe",width=3)
    draw.ellipse((29,1,35,7),fill="#ffe96e")
    for x in [18,37]:draw.rounded_rectangle((x,54,x+9,60),3,fill="#54ddbe")
    buff=io.BytesIO()
    img.save(buff,format="PNG")
    png=buff.getvalue()
    key=blake3(name.encode()+bytes([64,64])+name.encode()+len(png).to_bytes(8,"little")+png+bytes([0])).hexdigest()
    directory=desk.home/"data"/"Skins"
    directory.mkdir(parents=True,exist_ok=True)
    with zipfile.ZipFile(directory/(key+".zip"),"w") as archive:
        archive.writestr("skin.toml",'skin_version=2\nname="Signal"\n[[actor]]\nwho="agent:*"\nsize=32\nidle={file="actors/signal.png"}\n')
        archive.writestr(name,png)
    data["appearance.custom_skins"]={"custom-1":{"name":"Signal","skin_version":2,"_skin_assets":key,"actor":[{"who":"agent:*","size":32,"idle":{"file":name}}]}}
    data["appearance.motion_skin"]="custom-1"

def start(tag, size, actor=False, web=False):
    out=BASE/tag
    out.mkdir()
    desk=Desktop(EXE,out)
    values={"appearance.language":"en","appearance.interface_size":str(size),"appearance.color_theme":"darkest","appearance.skin":"adobe",
            "appearance.floating_panels_are_windows":False,"memory_cpu.performance_level_asked":True,
            "updates.check_automatically":False,"updates.install_automatically":False,"startup_repair.enable_home_screen":False,
            "previews.cache_frames_when_idle":False,"memory_cpu.performance_level":"high"}
    if actor:sample_actor(desk,values)
    if web:
        make(str(desk.home),{"Studio":(24,44,66)},'''<!doctype html><meta charset="utf-8"><style>
html,body{{background:rgb{color};color:#e6f4ff;margin:0;font:12px "Segoe UI"}}main{{padding:14px}}h3{{margin:0 0 10px}}button{{background:#65d5bf;padding:6px;border:0;border-radius:4px;margin:6px 6px 6px 0}}</style>
<main><h3>Frame Tools</h3>Selected layers<br><button>Align</button><button>Distribute</button></main>''',320)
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
    if level==150:
        for chord, wanted in [("Ctrl+-","125"),("Ctrl+=","150")]:
            desk.key(chord)
            wait(lambda:prefs(desk).get("appearance.interface_size")==wanted,"saved "+wanted,10)
            print("SAVED",chord,wanted,flush=True)
        assert not desk.find("Floating Panels Are Separate")
    desk.tap("^OK$")
    time.sleep(1)
    return box[3]-box[1]

def team(desk):
    click_menu(desk,"File/Collaborate/Teams...")
    time.sleep(1.3)
    capture(desk,"team-150")
    desk.key("Esc")
    time.sleep(1.2)

def market(desk):
    click_menu(desk,"Window/Plug-in Market")
    time.sleep(6)
    capture(desk,"market-150")
    wins=desk.d.floating()
    print("MARKET WINDOWS",wins,flush=True)
    for window in wins:
        items=Panels(window).read()
        print("MARKET UI",[s[0] for s in items][:18],flush=True)

def agents(desk):
    layers=desk.app.layers()
    print("LAYERS",layers,flush=True)
    path=next((x for x in layers if "Accent" in x),layers[0])
    for i in [0,1,2]:
        print("AGENT",desk.app.tool("attr_set",path=path,attr="transform:position",value={"type":"vec3","value":[160.+20*i,85.,0.]}),flush=True)
        time.sleep(0.35)
        ImageGrab.grab().save(desk.out/("actor-150-"+str(i)+".png"))
    capture(desk,"actor-150")

def page(desk):
    click_menu(desk,"Window/Extensions/Cover Studio")
    time.sleep(5)
    capture(desk,"web-150")
    region,count=where(ImageGrab.grab().convert("RGB"),(24,44,66))
    print("WEB",region,count,flush=True)
    assert count>1500
    wins=desk.d.floating()
    if not wins:return
    top=wins[0]
    U.SetForegroundWindow(top)
    r=W.RECT()
    U.GetWindowRect(top,C.byref(r))
    print("FLOAT",r.left,r.top,r.right,r.bottom,flush=True)
    if U.GetSystemMetrics(80)>1:
        monitors=[]
        cb=C.WINFUNCTYPE(W.BOOL,W.HANDLE,W.HDC,C.POINTER(W.RECT),W.LPARAM)
        def collect(hdc,handle,rect,lp):
            box=rect.contents
            monitors.append((box.left,box.top,box.right,box.bottom))
            return True
        U.EnumDisplayMonitors(0,None,cb(collect),0)
        left,up,right,down=next(b for b in monitors if b[:2]!=(0,0))
        desk.drag(((r.left+r.right)//2,r.top+12),((left+right)//2,up+140))
        time.sleep(1.4)
        ImageGrab.grab(all_screens=True).save(desk.out/"dual-monitor.png")
    desk.key("Ctrl+-")
    time.sleep(1.8)
    capture(desk,"float-shortcut")
    print("FLOAT SAVED",prefs(desk)["appearance.interface_size"],flush=True)

old=unsigned("1")
heights={}
try:
    for size in [100,125,150]:
        desk=start("ui-"+str(size),size)
        try:
            check(desk,"comp",lambda:comp(desk))
            capture(desk,"desktop-"+str(size))
            check(desk,"preferences",lambda:heights.update({size:appearance(desk,size)}))
            if size==150:
                check(desk,"team",lambda:team(desk))
                check(desk,"market",lambda:market(desk))
        finally:desk.stop()
    print("OK HEIGHTS",heights,flush=True)
    if len(heights)!=3 or any(abs(v-k*heights[100]/100)>2 for k,v in heights.items()):errors.append("button measurements")
    for title,fn in [("actor",agents),("web",page)]:
        desk=start(title,150,actor=title=="actor",web=title=="web")
        try:
            check(desk,"comp",lambda:comp(desk))
            check(desk,title,lambda:fn(desk))
        finally:desk.stop()
finally:
    unsigned(old)
print("ISSUES",errors,flush=True)
if errors:sys.exit(1)
