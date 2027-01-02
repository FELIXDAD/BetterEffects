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

def popup(pid,seen=None):
    h = None
    while True:
        h = U.FindWindowExW(None,h,"#32768",None)
        if not h:
            return
        found = W.DWORD()
        U.GetWindowThreadProcessId(W.HWND(h),C.byref(found))
        if found.value == pid and U.IsWindowVisible(W.HWND(h)):
            # Distinguish the first visible popup from the original measurement
            # that also waits for the UI thread to answer MN_GETHMENU.
            if seen is not None and not seen:
                seen.append(time.perf_counter())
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

def timing(bae):
    at, menu=bar_at(bae)
    times=[]
    visible=[]
    for i in range(3):
        seen=[]
        U.SetCursorPos(*at)
        time.sleep(.25)
        start=time.perf_counter()
        U.mouse_event(2,0,0,0,0)
        U.mouse_event(4,0,0,0,0)
        while time.perf_counter()-start < 5:
            if popup(bae.process.pid,seen)==menu and place(menu,1)[2]:
                break
        else: raise RuntimeError("no popup during timing")
        times.append(round(1000*(time.perf_counter()-start),3))
        visible.append(round(1000*(seen[0]-start),3))
        time.sleep(.45)
        chord("Esc")
        time.sleep(.65)
    print("First visible menu (ms)",visible,"median",statistics.median(visible))
    print("Press to visible menu with row rect (ms)",times,"median",statistics.median(times))
    return times

def right(bae,theme):
    panels=Panels(bae.window)
    panels.read()
    time.sleep(1)
    rows=panels.read()
    layers=[r for name,*r in rows if name.startswith("Layer 1 ") and name.endswith("Demo”")]
    print("UIA",[(n,*r) for n,*r in rows if "Demo" in n][:20])
    assert layers, "layer missing"
    click(*mid(layers[0]),right=True)
    time.sleep(1.7)
    bae.shot("Layer-Context-Menu")
    m=popup(bae.process.pid)
    assert m, "missing layer popup"
    for label in ["Effect","Group 00"]:
        names=[named(m,i) for i in range(U.GetMenuItemCount(m))]
        print("right click",label,names)
        i=names.index(label)
        U.SetCursorPos(*mid(place(m,i)))
        time.sleep(1.4)
        m=U.GetSubMenu(m,i)
        assert m
        bae.shot("Layer-"+label.replace(" ","-"))
    rows=[place(m,j) for j in range(U.GetMenuItemCount(m))]
    print("right child",len(rows),len(set(a for a,b,c,d in rows)))
    assert len(rows)==120 and len({r[0] for r in rows})>1 and lines(m,rows,theme)
    assert hit(bae,m,119,rows[-1])
    click(*mid(rows[-1]))
    time.sleep(2)
    result=bae.tool("script_run",source='var e=app.project.activeItem.layer(1).property("ADBE Effect Parade"); e.numProperties ? e.property(e.numProperties).matchName : "none";')
    print("right click applied",result[:220])
    assert "item-119" in result

def dpi_to(dpi):
    if scale()!=dpi:
        scale(dpi)
        time.sleep(3)
    assert scale()==dpi

def resize(w,h):
    import win32api as api
    assert os.environ.get("GITHUB_ACTIONS")=="true"
    for i in range(512):
        d=api.EnumDisplaySettings(None,i)
        if (d.PelsWidth,d.PelsHeight)==(w,h):
            assert api.ChangeDisplaySettings(d,0)==0
            time.sleep(3)
            break
    assert (U.GetSystemMetrics(0),U.GetSystemMetrics(1))==(w,h)
    print("Selected",w,h,flush=True)

def desktop(bae,dpi,theme,zoom):
    if dpi==200:
        # Windows limits scaling to 175% at 1080 pixels tall on this display.
        resize(1600,1200)
    dpi_to(dpi)
    bae.front()
    time.sleep(1)
    until(lambda:abs(bae.scale()*100-dpi)<1,6,None)
    work=W.RECT()
    U.SystemParametersInfoW(48,0,C.byref(work),0)
    width,height=U.GetSystemMetrics(0),U.GetSystemMetrics(1)
    print("DPI",dpi,bae.scale(),"screen",width,height,"work",work.right,work.bottom,"zoom",zoom)
    at,menu=bar_at(bae)
    click(*at)
    time.sleep(1.2)
    n=U.GetMenuItemCount(menu)
    groups=[named(menu,i) for i in range(n)]
    rows=[place(menu,k) for k in range(n)]
    breaks=[k for k in range(n) if U.GetMenuState(menu,k,0x400)&0x60]
    print("Parent",theme,dpi,n,breaks,sorted(set((a,c) for a,b,c,d in rows)),groups,rows)
    bae.shot(f"Effect-Menu-{dpi}-UI-{zoom}")
    ok=lines(menu, rows, theme)
    ok &= abs(bae.scale()*100-dpi)<1 and bool(breaks) and sum(x.startswith("Group ") for x in groups)==52
    ok &= len({r[0] for r in rows})==1+len(breaks)
    ok &= all(work.left<=a<c<=work.right and work.top<=b<d<=work.bottom for a,b,c,d in rows)
    print("Parent checks",ok,"MSAA",accessible(rows[0]))
    k=groups.index("Group 00")
    U.SetCursorPos(*mid(rows[k]))
    time.sleep(1.6)
    sub=U.GetSubMenu(menu,k)
    n=U.GetMenuItemCount(sub)
    cols=[place(sub,j) for j in range(n)]
    bae.shot(f"Effect-Submenu-{dpi}-UI-{zoom}")
    print("Child",n,sorted(set((a,c) for a,b,c,d in cols)),cols)
    assert n==120
    ok &= lines(sub,cols,theme)
    print("MSAA",accessible(cols[0]),accessible(cols[-1]))
    ok &= '119' in accessible(cols[-1])
    hits=sum(hit(bae,sub,j,r) for j,r in enumerate(cols))
    print("hits",hits,n)
    ok &= n==hits==120 and len({r[0] for r in cols})>=2 and all(0<=a<c<=width and 0<=b<d<=height for a,b,c,d in cols)
    if n==hits:
        U.SetCursorPos(*mid(cols[0]))
        time.sleep(.65)
        def focus():
            return [i for i in range(n) if U.GetMenuState(sub,i,0x400)&0x80]
        begin=focus()
        chord("Right")
        time.sleep(.5)
        right=focus()
        bae.shot(f"Right-{dpi}-UI-{zoom}")
        chord("Left")
        time.sleep(.5)
        left=focus()
        print("Cross column",begin,right,left)
        ok &= begin==left==[0] and len(right)==1 and cols[right[0]][0]>cols[0][0]
        U.SetCursorPos(*mid(cols[-1]))
        time.sleep(.6)
        last=focus()
        chord("E")
        time.sleep(.45)
        print("Mnemonic",last,focus())
        ok &= last==[119] and focus()==[0]
    print("Desktop checks",theme,dpi,zoom,ok)
    assert ok

def close():
    chord("Esc Esc Esc")
    time.sleep(.7)

if __name__=="__main__":
    assert os.environ.get("GITHUB_ACTIONS")=="true"
    original=scale()
    success=True
    exe,out=map(lambda s:Path(s).resolve(),sys.argv[1:3])
    cases=[("darkest",50,[100])] if len(sys.argv)==3 else [("darkest",90,[100,150,200]),("light",200,[100])]
    try:
        if len(sys.argv)>3:
            # Compare the new development baseline to its candidate on this same host.
            dpi_to(100)
            base=start(Path(sys.argv[3]).resolve(),out/"base","darkest",90)
            try:
                assert base.scale()==1
                print("Baseline",100,timing(base))
            except Exception:
                traceback.print_exc()
                success=False
            finally: stop(base)
            dpi_to(150)
            for label,path in [("Baseline",Path(sys.argv[3]).resolve()),("Candidate",exe)]:
                window=start(path,out/(label+"150"),"darkest",90)
                try:
                    assert abs(window.scale()-1.5)<.01
                    print(label,150,timing(window))
                except Exception:
                    traceback.print_exc()
                    success=False
                finally: stop(window)
            dpi_to(100)
        for theme,zoom,steps in cases:
            dpi_to(100)
            bae=start(exe,out/(theme+str(zoom)),theme,zoom)
            try:
                if zoom==90:
                    try: print("Candidate",100,timing(bae))
                    except Exception:
                        traceback.print_exc()
                        success=False
                        close()
                for dpi in steps:
                    try: desktop(bae,dpi,theme,zoom)
                    except Exception:
                        traceback.print_exc()
                        success=False
                        bae.shot("Failure-"+str(dpi))
                    finally: close()
                if zoom==90:
                    dpi_to(100)
                    if U.GetSystemMetrics(1)!=1080:
                        resize(1920,1080)
                    bae.front()
                    try: right(bae,theme)
                    except Exception:
                        traceback.print_exc()
                        success=False
                        bae.shot("Right-Failure")
            finally: stop(bae)
    finally:
        dpi_to(original)
    assert success
