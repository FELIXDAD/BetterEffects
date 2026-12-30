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
        if sys.argv[2]=="contrast": assert current().dwFlags&1
        else: assert all(winreg.QueryValueEx(key,name)[0]==int(sys.argv[2]!="light") for name in ("SystemUsesLightTheme","AppsUseLightTheme"))
    d.hand.click(d.middle("^Layer$", (0,20,700,50)))
    time.sleep(2)
    def sub():
        return [r for h in d.menus() for name,*r in d.inside(h) if re.match("^New($|\\s)",name)]
    item=until(sub,10,"Layer > New")
    if item: d.hand.put(*middle(item[0]))
    elif d.menus(): press("Home Right")
    else: raise AssertionError("no open menu")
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


class HighContrast(C.Structure):
    _fields_=[("cbSize",W.UINT),("dwFlags",W.DWORD),("scheme",W.LPWSTR)]

def current():
    x=HighContrast()
    x.cbSize=C.sizeof(x)
    assert U.SystemParametersInfoW(0x42,x.cbSize,C.byref(x),0)
    return x

def apply(flags):
    x=current()
    x.dwFlags=flags
    assert U.SystemParametersInfoW(0x43,x.cbSize,C.byref(x),3),C.get_last_error()
    time.sleep(4)
    print("high contrast flags",current().dwFlags,flush=True)
    assert (current().dwFlags&1)==(flags&1)

def run():
    dest=os.path.abspath("native/"+sys.argv[2])
    os.makedirs(dest,exist_ok=True)
    os.environ["BAE_LANG"]="en"
    light=sys.argv[2]=="light"
    b=Bae(os.path.abspath(sys.argv[1]),dest,{"appearance.color_theme":"light" if light else "darkest","previews.cache_frames_when_idle":False,"startup_repair.enable_home_screen":False})
    try:
        until(b.endpoint,90,"endpoint")
        b.prepared(180)
        b.front()
        assert U.GetForegroundWindow()==b.window,'BAE window not active'
        d=Mouse(b,"")
        ready=d.script('var c=app.project.items.addComp("Scene",640,360,1,2,25);c.openInViewer();"ready";')
        assert "ready" in ready
        d.settle()
        time.sleep(3)
        if sys.argv[2]=="save":
            press("Ctrl+Shift+S")
            assert until(b.dialog,30,"Save As dialog")
            time.sleep(4)
            b.shot("save_as")
            press("Esc")
            return
        samples=menus(d,b)
        if sys.argv[2]=="theme":assert max(samples)<128,samples
        if light:assert min(samples)>=128,samples
    finally:
        b.shot("end")
        b.process.kill()
        b.process.wait()

key=r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"
with winreg.CreateKey(winreg.HKEY_CURRENT_USER,key) as settings:
    for name in ("SystemUsesLightTheme","AppsUseLightTheme"):
        winreg.SetValueEx(settings,name,0,winreg.REG_DWORD,int(sys.argv[2]!="light"))
U.SendMessageTimeoutW(0xffff,0x1a,0,C.c_wchar_p("ImmersiveColorSet"),2,3000,None)
time.sleep(2)
if sys.argv[2]=="contrast":
    was=current().dwFlags
    try:
        apply(was|1)
        run()
    finally:apply(was)
else: run()
