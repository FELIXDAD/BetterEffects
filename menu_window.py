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
        group = 0 if i<50 else 1+(i-50)%23
        part=effect.replace('id = "posterize"',f'id = "item-{i}"')
        part=part.replace('name = "Posterize (example)"',f'name = "Example {i:03d}"')
        part=part.replace('category = "Stylize"',f'category = "{prefix} {group:02d}"')
        if i==3:
            part=part.replace(prefix+" 00", prefix+" 00  ")
        effects.append("[[effect]]"+part)
    f.write_text(header+"".join(effects),encoding="utf-8")
    return prefix

def check(exe, out, lang):
    out.mkdir(parents=True)
    prefix=make_plugins(out/"extensions",lang)
    os.environ.update(BAE_LANG=lang, BAE_PLUGIN_PATH=str(out/"extensions"), BAE_AEX_ONLY_PLUGIN_PATH="1", BAE_AEX_PLUGIN_PATH=str(out/"empty"))
    bae=Bae(str(exe),str(out),{"startup_repair.enable_home_screen":False,"memory_cpu.performance_level_asked":True,"appearance.language":lang})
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
        for dpi in [125,150]:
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
                ok &= n==50 and len(set(a for a,b,c,d in cols))>=2 and all(work.left<=a<c<=work.right and work.top<=b<d<=work.bottom for a,b,c,d in cols)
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
        for lang in ("en","zh"):
            if scale()!=125:scale(125)
            time.sleep(1)
            success &= check(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve()/lang,lang)
    finally:
        scale(original)
    assert success
