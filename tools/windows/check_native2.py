import ctypes as C
from ctypes import wintypes as W
import os, re, sys, time, winreg
from PIL import ImageGrab, ImageStat
from bae_window import Bae, U, until
from use_mouse import Mouse, middle
from press_keys import press

def rect(window):
    r=W.RECT()
    U.GetWindowRect(window,C.byref(r))
    return r.left,r.top,r.right,r.bottom

def children(b):
    out=[]
    def visit(w, _):
        pid = W.DWORD()
        U.GetWindowThreadProcessId(w,C.byref(pid))
        if pid.value == b.process.pid and w != b.window and U.IsWindowVisible(w):
            l,t,r,bot=rect(w)
            if r-l>130 and bot-t>90:
                out.append(w)
        return True
    U.EnumWindows(C.WINFUNCTYPE(W.BOOL,W.HWND,W.LPARAM)(visit),0)
    return out

def color(box):
    l,t,r,b=box
    return ImageStat.Stat(ImageGrab.grab((l+3,t+3,r-3,b-3)).convert('L')).median[0]

def menus(d, b):
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER,r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize") as key:
        assert all(winreg.QueryValueEx(key,name)[0]==1 for name in ("SystemUsesLightTheme","AppsUseLightTheme"))
    d.hand.click(d.middle("^Layer$", (0,20,700,50)))
    time.sleep(2)
    def sub():
        return [r for h in d.menus() for name,*r in d.inside(h) if re.match("^New($|\\s)",name)]
    item=until(sub,10,"Layer > New")[0]
    d.hand.put(*middle(item))
    time.sleep(3)
    b.shot("native_menu")
    boxes = sorted([rect(w) for w in d.menus()])
    press("Esc Esc")
    time.sleep(1)
    assert len(boxes)>=2,boxes
    samples = [color((400,1,700,22)),color((400,24,700,42))]
    snap = os.path.join(b.out, "01_native_menu.png")
    from PIL import Image
    image=Image.open(snap).convert("L")
    for l,t,r,bot in boxes:
        samples.append(ImageStat.Stat(image.crop((l+4,t+4,r-4,bot-4))).median[0])
    print("title, bar and native menus median luminance",samples,flush=True)
    return samples

def float_panel(d,b):
    assert U.GetSystemMetrics(80)==1, "runner has multiple monitors"
    U.ShowWindow(b.window,9)
    time.sleep(1)
    U.SetWindowPos(b.window,0,50,45,1230,865,0x14)
    time.sleep(3)
    before=children(b)
    b.shot("one-screen")
    d.hand.click(d.middle("^Project · Panel Menu$"))
    time.sleep(3)
    b.shot("panel_menu")
    d.hand.click(d.middle("^Undock Panel$"))
    time.sleep(5)
    b.shot("undock")
    floating=[w for w in children(b) if w not in before]
    print("main",rect(b.window),"floats",[rect(w) for w in floating],flush=True)
    if not floating:
        return False
    w=floating[0]
    left,top,right,bot=rect(w)
    start=((left+right)//2,top+12)
    d.hand.drag(start,(1560,120),hold=1.5)
    time.sleep(4)
    b.shot("outside")
    print("dragged panel",rect(w),flush=True)
    return rect(w)[0]>rect(b.window)[2]

def run():
    dest=os.path.abspath("native/"+sys.argv[2])
    os.makedirs(dest,exist_ok=True)
    os.environ["BAE_LANG"]="en"
    os.environ.pop("BAE_NATIVE_FLOATING",None)
    b=Bae(os.path.abspath(sys.argv[1]),dest,{"appearance.color_theme":"light" if sys.argv[2]=="light" else "darkest","previews.cache_frames_when_idle":False,"startup_repair.enable_home_screen":False})
    try:
        until(b.endpoint,90,"endpoint")
        b.prepared(180)
        b.front()
        d=Mouse(b,"")
        ready=d.script('var c=app.project.items.addComp("Scene",640,360,1,2,25);c.openInViewer();"ready";')
        assert "ready" in ready
        d.settle()
        time.sleep(3)
        if sys.argv[2] in ("old","theme","light"):
            samples=menus(d,b)
            if sys.argv[2]=="old": assert max(samples[2:])>=128,samples
            if sys.argv[2]=="theme": assert max(samples)<128,samples
            if sys.argv[2]=="light": assert min(samples)>=128,samples
        if sys.argv[2] in ("before","floating"):
            outside=float_panel(d,b)
            print("independent window outside",outside,flush=True)
            if sys.argv[2]=="floating": assert outside
            else: assert not outside
    finally:
        b.shot("end")
        b.process.kill()
        b.process.wait()
run()
