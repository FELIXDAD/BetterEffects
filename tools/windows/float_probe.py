"""Exercise native floating surfaces. Only on a throwaway Windows runner."""
import os, re, sys, time, traceback
from pathlib import Path
from bae_window import Bae, U, C, W, until
from press_keys import press
from use_mouse import Mouse
from drag_edges import edges

exe, out = (Path(arg).resolve() for arg in sys.argv[1:3])
out.mkdir(parents=True, exist_ok=True)
os.environ.update(HOME=str(out), BAE_NATIVE_FLOATING="1")
app = Bae(str(exe), str(out), {"appearance.language":"en", "startup_repair.enable_home_screen":False,
                               "previews.cache_frames_when_idle":False})
screens = []
def monitor(h, dc, rect, data):
    r = rect.contents
    screens.append((r.left, r.top, r.right, r.bottom))
    return True
U.EnumDisplayMonitors(None, None, C.WINFUNCTYPE(W.BOOL,W.HANDLE,W.HDC,C.POINTER(W.RECT),W.LPARAM)(monitor), 0)
print("Displays",screens)
if len(screens) < 2:
    print("SKIP cross-monitor movement: single display, moving to the edge does not change DPI")
counts = dict(detach=0, dock=0, minimize=0, restore=0, close=0, cross=0, move=0)
scene = """
var c=app.project.items.addComp("Surface",480,270,1,20,25);
var l=c.layers.addSolid([0.3,0.5,0.55],"Swatch",180,150,1,20);
var r=l.property("Transform").property("Rotation");
r.setValueAtTime(0,0);r.setValueAtTime(20,1440);
l.property("Effects").addProperty("ADBE Fill");
c.openInViewer();l.selected=true;"ready";
"""
def wait(f, desc, timeout=9):
    end = time.time() + timeout
    while time.time()<end:
        assert app.process.poll() is None, "BAE exited"
        result=f()
        if result:
            time.sleep(.2)
            return result
        time.sleep(.12)
    raise RuntimeError(desc+" windows="+str(windows()))

def windows():
    found = {}
    def one(hwnd, _):
        pid = W.DWORD()
        U.GetWindowThreadProcessId(hwnd,C.byref(pid))
        if pid.value == app.process.pid and hwnd!=app.window and U.IsWindowVisible(hwnd):
            title=C.create_unicode_buffer(256)
            U.GetWindowTextW(hwnd,title,256)
            r=edges(hwnd)
            if r[2]-r[0] > 115 and r[3]-r[1] > 80:
                found[hwnd]=(title.value,r)
        return True
    U.EnumWindows(C.WINFUNCTYPE(W.BOOL,W.HWND,W.LPARAM)(one),0)
    return found

def tab(name):
    tabs = mouse.rects(name)
    tabs = [(l,t,r,b) for l,t,r,b in tabs if 0 < b-t < 38 and 24 < r-l < 350]
    if not tabs: return None
    l,t,r,b=min(tabs,key=lambda box:box[1])
    return ((l+r)/2,(t+b)/2)

def detach(name,at):
    initial=windows()
    origin=wait(lambda:tab(name),name)
    mouse.hand.drag(origin,app.at(at),keys=("Ctrl",),hold=.7)
    win=wait(lambda:next((h for h in windows() if h not in initial),None),"not detached "+name)
    counts["detach"]+=1
    print("native",name,origin,win,windows()[win],U.GetDpiForWindow(win))
    return win

def move(win):
    l,t,r,b=edges(win)
    start=U.GetDpiForWindow(win)
    dest=next((s for s in screens if not (s[0]<=0<s[2] and s[1]<=0<s[3])),None)
    x,y=(dest[0]+50,dest[1]+50) if dest else (max(12,1880-(r-l)),145)
    assert U.SetWindowPos(win,None,x,y,0,0,0x15)
    wait(lambda:edges(win)[:2]!=(l,t),"no move")
    print("moved",edges(win),start,U.GetDpiForWindow(win))
    if dest:
        x0,y0,_,_=edges(win)
        assert dest[0]<=x0<dest[2] and dest[1]<=y0<dest[3]
        counts["cross"]+=1
    counts["move"]+=1
    U.ShowWindow(win,6)
    wait(lambda:U.IsIconic(win),"not minimized")
    counts["minimize"]+=1
    U.ShowWindow(win,9)
    wait(lambda:not U.IsIconic(win) and win in windows(),"not restored")
    counts["restore"]+=1
    # A slow redraw may leave a newly detached tab right over the target.
    # Always separate the two windows before starting another drag.
    assert U.SetWindowPos(win,None,505,246,0,0,0x15)
    wait(lambda:edges(win)[:2]==(505,246),"restore position")
    time.sleep(1.0)

def dock(win, target):
    l,t,r,b=edges(win)
    mouse.hand.drag((l+45,t+int(45*app.scale())),target,hold=1.2)
    wait(lambda:not U.IsWindow(win),"no dock")
    counts["dock"]+=1

def close(win):
    assert U.PostMessageW(win,0x10,0,0)
    wait(lambda:not U.IsWindow(win),"no close")
    counts["close"]+=1

try:
    assert until(app.endpoint,60,"endpoint")
    app.prepared()
    app.front()
    print(app.tool("script_run",source=scene)[:250])
    time.sleep(2)
    mouse=Mouse(app,"")
    app.shot("start")
    fx=r"^Effect Controls(?: [^·]*)?$"
    project=r"^Project$"
    print("tabs", [i[:5] for i in mouse.panels.read() if i[2]<121][:40])
    if not tab(fx):
        press("F3")
        time.sleep(1)
    original=wait(lambda:tab(fx),"effect controls tab")
    print("initial effect controls",original)
    press("Space")
    time.sleep(2)
    # Exercise a rendering panel with the project beside it, with repeated
    # native close, display moves, minimization, restore and re-docking.
    for i in range(30):
        e=detach(fx,(.34,.25))
        p=next((h for h in windows() if h!=e),None)
        if not p:
            p=detach(project,(.57,.14))
        if i in (0,29): app.shot("two-"+str(i))
        move(e)
        close(p)
        U.SetForegroundWindow(app.window)
        time.sleep(.2)
        press("Ctrl+0")
        time.sleep(1)
        wait(lambda:tab(project) or len(windows())==2,"no Project")
        place=wait(lambda:tab(project),"Project was not reopened")
        print("target",place,windows())
        U.SetForegroundWindow(e)
        time.sleep(.45)
        dock(e,(place[0]+6,place[1]))
        wait(lambda:tab(fx),"effect controls not docked")
        print("iteration",i+1,counts)
        if i in (0,29): app.shot("docked-"+str(i))
        if i%5==4:
            print("playhead",app.tool("script_run", source="String(app.project.activeItem.time);")[:150])
            press("Space")
    assert app.process.poll() is None
except Exception:
    app.shot("failure")
    traceback.print_exc()
    raise
finally:
    print("Final",counts)
    app.process.kill()
    app.process.wait()
    app.log.close()
    log=Path(app.log.name).read_text(encoding="utf-8",errors="replace")
    matches=[line[:300] for line in log.splitlines() if re.search(r'device (was )?lost|GPU device|driver stopped|DXGI_ERROR|surface lost|surface error|cannot recreate|floating window frame skipped|[Pp]anicked|device removed|显卡|已停用',line,re.I)]
    print("Diagnostics",len(matches),*matches[:20],sep="\n")
