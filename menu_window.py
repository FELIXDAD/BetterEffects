"""Measure the system Effect menu at three scales. Only on a disposable Windows CI desktop."""
import ctypes as C
import os
from pathlib import Path
import shutil
import sys
import time

sys.path.insert(0, "tools/windows")
from bae_window import Bae, U, W, ESC, click, press, until
from change_scale import scale

U.GetMenu.restype = U.GetSubMenu.restype = W.HMENU
U.GetMenu.argtypes = [W.HWND]
U.GetSubMenu.argtypes = [W.HMENU, C.c_int]
U.GetMenuItemCount.argtypes = [W.HMENU]
U.GetMenuStringW.argtypes = [W.HMENU, W.UINT, W.LPWSTR, C.c_int, W.UINT]
U.GetMenuState.argtypes = [W.HMENU, W.UINT, W.UINT]
U.GetMenuItemRect.argtypes = [W.HWND, W.HMENU, W.UINT, C.POINTER(W.RECT)]
U.GetMenuItemRect.restype = W.BOOL

U.WindowFromPoint.argtypes=[W.POINT]
U.WindowFromPoint.restype=W.HWND
U.GetClassNameW.argtypes=[W.HWND,W.LPWSTR,C.c_int]
U.MenuItemFromPoint.argtypes=[W.HWND,W.HMENU,W.POINT]
U.MenuItemFromPoint.restype=C.c_int

def hit(window,sub,j,row):
    a,b,c,d=row
    point=W.POINT((a+c)//2,(b+d)//2)
    top=U.WindowFromPoint(point)
    kind=C.create_unicode_buffer(128)
    U.GetClassNameW(top,kind,128)
    pid=W.DWORD()
    U.GetWindowThreadProcessId(W.HWND(top),C.byref(pid))
    i=U.MenuItemFromPoint(window.window,sub,point)
    if i<0:i=U.MenuItemFromPoint(None,sub,point)
    valid=kind.value=='#32768' and pid.value==window.process.pid and i==j
    if not valid:print("not hittable",row,kind.value,pid.value,i,j)
    return valid

def accessible(row):
    # Ask the public MSAA service at a real menu row. Win64 VARIANT is 24 bytes.
    class Variant(C.Structure):
        _fields_=[('kind',W.WORD),('pad',W.WORD*3),('child',C.c_uint64*2)]
    p=C.c_void_p()
    child=Variant()
    a,b,c,d=row
    point=W.POINT((a+c)//2,(b+d)//2)
    api=C.OleDLL('oleacc').AccessibleObjectFromPoint
    api.argtypes=[W.POINT,C.POINTER(C.c_void_p),C.POINTER(Variant)]
    api(point,C.byref(p),C.byref(child))
    table=C.cast(p,C.POINTER(C.POINTER(C.c_void_p))).contents
    get=C.WINFUNCTYPE(C.c_long,C.c_void_p,Variant,C.POINTER(C.c_void_p))(table[10])
    release=C.WINFUNCTYPE(C.c_ulong,C.c_void_p)(table[2])
    bstr=C.c_void_p()
    try:
        hr=get(p,child,C.byref(bstr))
        return C.wstring_at(bstr) if hr==0 and bstr else str(hr)
    finally:
        if bstr:C.windll.oleaut32.SysFreeString(bstr)
        release(p)

def named(menu, i):
    name = C.create_unicode_buffer(256)
    U.GetMenuStringW(menu, i, name, 256, 0x400)
    return name.value.replace("&", "").partition("\t")[0].partition("(")[0].strip()

def place(menu, i, window=None):
    r = W.RECT()
    if not U.GetMenuItemRect(window, menu, i, C.byref(r)):
        return (0,0,0,0)
    return r.left, r.top, r.right, r.bottom

def make_plugins(where, lang):
    sample=Path("plugins/examples/posterize")
    dest=where/"columns"
    shutil.copytree(sample,dest)
    f=dest/"bae-plugin.toml"
    header,effect=f.read_text(encoding="utf-8").split("[[effect]]")
    effect=effect.replace('implementation = "wgsl"', 'implementation = "wgsl"\nentry = "posterize"')
    names = ["Group", "示例分组"]
    prefix=names[lang=="zh"]
    effects=[]
    for i in range(300):
        group = 0 if i<120 else 1+(i-120)%51
        part=effect.replace('id = "posterize"',f'id = "item-{i}"')
        part=part.replace('name = "Posterize (example)"',f'name = "Effect {i:03d}"')
        part=part.replace('category = "Stylize"',f'category = "{prefix} {group:02d}"')
        if i==3:
            part=part.replace(prefix+" 00", prefix+" 00  ")
        effects.append("[[effect]]"+part)
    f.write_text(header+"".join(effects),encoding="utf-8")
    return prefix

def lines(menu, rows, theme):
    from PIL import ImageGrab
    im = ImageGrab.grab()
    tone = 0xda if theme == "light" else 0x40
    y0 = min(b for a,b,c,d in rows)
    y1 = max(d for a,b,c,d in rows)
    first = rows[0][0]
    for i,(a,b,c,d) in enumerate(rows):
        if a == first or rows[i-1][0] == a:
            continue
        flags = U.GetMenuState(menu,i,0x400)
        for y in (y0+5, (y0+y1)//2, y1-5):
            band = [im.getpixel((x,y))[:3] for x in range(a-2,a+3)]
            print("divider",theme,hex(flags),a,y,band)
            if flags & 0x60 != 0x40 or band.count((tone,)*3) != 1 or (255,)*3 in band:
                return False
    return True

from press_keys import Panels, press as chord
import traceback
import statistics
U.SendMessageTimeoutW.argtypes = [W.HWND,W.UINT,W.WPARAM,W.LPARAM,W.UINT,W.UINT,C.POINTER(C.c_size_t)]

def popup(pid):
    h = None
    while True:
        h = U.FindWindowExW(None,h,"#32768",None)
        if not h:
            return
        found = W.DWORD()
        U.GetWindowThreadProcessId(W.HWND(h),C.byref(found))
        if found.value == pid and U.IsWindowVisible(W.HWND(h)):
            handle = C.c_size_t()
            if U.SendMessageTimeoutW(h,0x1e1,0,0,2,300,C.byref(handle)) and handle.value:
                return handle.value

def mid(r):
    a,b,c,d=r
    assert a<c and b<d, r
    return (a+c)//2,(b+d)//2

def bar_at(bae):
    bar=U.GetMenu(bae.window)
    names=[named(bar,i) for i in range(U.GetMenuItemCount(bar))]
    idx=next(i for i,s in enumerate(names) if s in ("Effect","Effects","效果"))
    return mid(place(bar,idx,bae.window)), U.GetSubMenu(bar,idx)

def start(exe,where,theme,zoom):
    where.mkdir(parents=True)
    prefix=make_plugins(where/"extensions","en")
    os.environ.update(BAE_LANG="en",BAE_PLUGIN_PATH=str(where/"extensions"),BAE_AEX_ONLY_PLUGIN_PATH="1",BAE_AEX_PLUGIN_PATH=str(where/"empty"))
    bae=Bae(str(exe),str(where),{"startup_repair.enable_home_screen":False,"memory_cpu.performance_level_asked":True,"appearance.language":"en","appearance.interface_size":str(zoom),"appearance.color_theme":theme,"updates.check_automatically":False})
    try:
        until(bae.endpoint,60,"endpoint")
        bae.prepared(65)
        print(bae.tool("script_run", source="""
            var c = app.project.items.addComp("Effect Menu",640,360,1,5,30);
            var layer = c.layers.addSolid([0.11,0.28,0.42],"Demo",320,180,1,5);
            c.openInViewer(); layer.selected=true; c.name;
        """)[:250])
        time.sleep(3)
        bae.front()
        time.sleep(1)
        return bae
    except Exception:
        stop(bae)
        raise

def stop(bae):
    bae.process.kill()
    bae.process.wait()
    bae.log.close()

def dpi_to(dpi):
    if scale()!=dpi:
        scale(dpi)
        time.sleep(3)
    assert scale()==dpi
def modes():
    import win32api as api, win32gui as gui, win32con as con
    from change_scale import display, Scale
    seen={}
    for i in range(512):
        try: d=api.EnumDisplaySettings(None,i)
        except Exception: break
        seen[(d.PelsWidth,d.PelsHeight)]=d
    print("Desktop resolutions",sorted(seen))
    selected=max(seen,key=lambda k:min(k[0]/1024,k[1]/600))
    print("Mode for greatest scaling",selected)
    if os.environ.get("GITHUB_ACTIONS")!="true": raise ValueError("CI only")
    res=api.ChangeDisplaySettings(seen[selected],0)
    print("Result",res)
    time.sleep(2)
    before=scale()
    try:
        for i in [100,150,175,200,225,250]:
            adapter,source=display()
            asked=Scale(-3,C.sizeof(Scale),adapter,source)
            assert U.DisplayConfigGetDeviceInfo(C.byref(asked))==0
            print("Limits",asked.least,asked.now,asked.most,flush=True)
            try:
                scale(i)
                time.sleep(2)
                h=gui.CreateWindow('Static','DPI probe',con.WS_OVERLAPPEDWINDOW,120,120,200,150,0,0,0,None)
                try:
                    print("DPI probe",i,"setting",scale(),"actual",U.GetDpiForWindow(h),"system",U.GetDpiForSystem(),"resolution",U.GetSystemMetrics(0),U.GetSystemMetrics(1))
                finally: gui.DestroyWindow(h)
            except Exception:
                traceback.print_exc()
    finally:scale(before)

if __name__=="__main__":
    assert os.environ.get("GITHUB_ACTIONS")=="true"
    if sys.argv[1]=="modes":
        modes()
    else:
        dpi_to(100)
        bae=start(Path(sys.argv[1]).resolve(), Path("trace").resolve(),"darkest",90)
        try:
            place,title=bar_at(bae)
            U.SetCursorPos(*place)
            time.sleep(1)
            for i in range(6):
                U.mouse_event(2,0,0,0,0)
                U.mouse_event(4,0,0,0,0)
                time.sleep(1)
                chord("Esc")
                time.sleep(1)
        finally:stop(bae)
