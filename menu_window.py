"""Measure the system Effect menu at two scales. Only on a disposable Windows CI desktop."""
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
    names = ["Example Group", "示例分组"]
    prefix=names[lang=="zh"]
    effects=[]
    for i in range(300):
        group = 0 if i<120 else 1+(i-120)%23
        part=effect.replace('id = "posterize"',f'id = "item-{i}"')
        part=part.replace('name = "Posterize (example)"',f'name = "Example {i:03d}"')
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

def check(exe, out, lang, theme):
    out.mkdir(parents=True)
    prefix=make_plugins(out/"extensions",lang)
    os.environ.update(BAE_LANG=lang, BAE_PLUGIN_PATH=str(out/"extensions"), BAE_AEX_ONLY_PLUGIN_PATH="1", BAE_AEX_PLUGIN_PATH=str(out/"empty"))
    bae=Bae(str(exe),str(out),{"startup_repair.enable_home_screen":False,"memory_cpu.performance_level_asked":True,"appearance.language":lang,"appearance.color_theme":theme})
    ok=True
    try:
        until(bae.endpoint,60,"endpoint")
        bae.prepared(80)
        print(bae.tool("script_run", source="""
            var c = app.project.items.addComp("Demo",640,360,1,5,30);
            var layer = c.layers.addSolid([0.11,0.28,0.42],"Demo",320,180,1,5);
            c.openInViewer(); layer.selected=true; c.name;
        """)[:180], flush=True)
        time.sleep(2)
        bae.front()
        for dpi in ([125,150] if theme=="darkest" else [125]):
            if scale()!=dpi:scale(dpi)
            time.sleep(2)
            bae.front()
            work=W.RECT()
            U.SystemParametersInfoW(48,0,C.byref(work),0)
            print("DPI",dpi,bae.scale(),"screen",U.GetSystemMetrics(0),U.GetSystemMetrics(1),flush=True)
            bar=U.GetMenu(bae.window)
            names=[named(bar,i) for i in range(U.GetMenuItemCount(bar))]
            print("BAR",names,flush=True)
            idx=next(i for i,s in enumerate(names) if s in ("Effect","Effects","效果"))
            a,b,c,d=place(bar,idx,bae.window)
            assert a<c and b<d
            click((a+c)//2,(b+d)//2)
            time.sleep(1.0)
            menu=U.GetSubMenu(bar,idx)
            n=U.GetMenuItemCount(menu)
            groups=[named(menu,i) for i in range(n)]
            rows=[place(menu,k) for k in range(n)]
            breaks=[k for k in range(n) if U.GetMenuState(menu,k,0x400)&0x60]
            print("RESULT",lang,dpi,n,breaks,sorted(set((a,c) for a,b,c,d in rows)),sorted(set(d-b for a,b,c,d in rows)),groups,flush=True)
            print("bounds",work.right,work.bottom,rows,flush=True)
            bae.shot(f"{lang}-{dpi}")
            if dpi==125:
                ax,ay,bx,by=rows[4]
                U.SetCursorPos((ax+bx)//2,(ay+by)//2)
                time.sleep(.65)
                bae.shot(f"{lang}-{dpi}-hover")
            ok &= lines(menu, rows, theme)
            print("types", [hex(U.GetMenuState(menu,j,0x400)) for j in [0,1,6]],flush=True)
            print("MSAA parent",accessible(rows[0]),flush=True)
            ok &= (abs(bae.scale()*100-dpi)<1 and (U.GetSystemMetrics(0),U.GetSystemMetrics(1))==(1920,1080)
                   and bool(breaks) and sum(x.startswith(prefix) for x in groups)==24
                   and len(set(a for a,b,c,d in rows))==1+len(breaks)
                   and all(work.left<=a<c<=work.right and work.top<=b<d<=work.bottom for a,b,c,d in rows))
            if prefix+" 00" in groups and all(rows[groups.index(prefix+" 00")][2:]):
                k=groups.index(prefix+" 00")
                a,b,c,d=rows[k]
                U.SetCursorPos((a+c)//2,(b+d)//2)
                time.sleep(1.7)
                sub=U.GetSubMenu(menu,k)
                n=U.GetMenuItemCount(sub)
                cols=[place(sub,j) for j in range(n)]
                bae.shot(f"{lang}-{dpi}-nested")
                print("child",n,cols,sorted(set((a,c) for a,b,c,d in cols)),flush=True)
                # Win32 places a cascade over the taskbar. Check the physical screen,
                # the topmost window owner and an independent hit-test for each item.
                if not n:raise RuntimeError("no menu")
                ok &= lines(sub, cols, theme)
                print("MSAA last",accessible(cols[-1]),flush=True)
                ok &= '119' in accessible(cols[-1])
                hits=sum(hit(bae,sub,j,r) for j,r in enumerate(cols))
                print("hits",hits,n)
                ok &= n==hits==120 and len(set(a for a,b,c,d in cols))>=2 and all(0<=a<c<=1920 and 0<=b<d<=1080 for a,b,c,d in cols)
                if n==hits==120:
                    last=max(range(n),key=lambda j:cols[j][3])
                    for j in [last,n-1]:
                        a,b,c,d=cols[j]
                        U.SetCursorPos((a+c)//2,(b+d)//2)
                        time.sleep(.65)
                        focused=bool(U.GetMenuState(sub,j,0x400)&0x80)
                        print("hover",lang,dpi,j,focused,flush=True)
                        ok &= focused
                    if dpi==125:
                        press(0x45)
                        time.sleep(.6)
                        highlighted=[i for i in range(n) if U.GetMenuState(sub,i,0x400)&0x80]
                        print("after E",highlighted,flush=True)
                        ok &= highlighted==[0]
                    if dpi==150:
                        U.mouse_event(2,0,0,0,0)
                        time.sleep(.1)
                        U.mouse_event(4,0,0,0,0)
                        time.sleep(2)
                        response=bae.tool("script_run", source='var e=app.project.activeItem.layer(1).property("ADBE Effect Parade"); e.numProperties ? e.property(1).matchName : "none";')
                        print("clicked",response[:220],flush=True)
                        ok &= 'item-119' in response
                        continue
            else:ok=False
            press(ESC);press(ESC);time.sleep(.4)
    finally:
        bae.process.kill()
        bae.process.wait()
    return ok

if __name__=="__main__":
    assert os.environ.get("GITHUB_ACTIONS")=="true"
    original=scale()
    print("original scale",original,flush=True)
    success=True
    try:
        for lang,theme in [("zh","darkest"),("zh","light"),("en","darkest")]:
            if scale()!=125:scale(125)
            time.sleep(1)
            try:success &= check(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve()/(lang+"-"+theme),lang,theme)
            except Exception:
                import traceback; traceback.print_exc(); success=False
    finally:
        scale(original)
    assert success
