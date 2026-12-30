"""The unchanged browser code and installed Stagger example in a release build."""
import ctypes as C
import json
import os
from pathlib import Path
import shutil
import sys
import time

from bae_window import U, W, click, until
from panels_remember import ready
from press_keys import press

label = sys.argv[2]
out = Path("results", label).resolve()
home = Path("work", "profile-" + label).resolve()
out.mkdir(exist_ok=True, parents=True)
(home / "config").mkdir(exist_ok=True, parents=True)
if label == "windows":
    sample = home / "plugins" / "stagger"
    shutil.copytree("work/stagger", sample)
    # This pre-release branch still advertises 0.2.12 to its own plug-ins.
    file = sample / "bae-plugin.toml"
    file.write_text(file.read_text().replace('host = ">=0.2.14"', 'host = ">=0.2.12"'))

bae, d = ready(os.path.abspath(sys.argv[1]), str(out), home=str(home))


def browser():
    rects = []
    def visit(w, data):
        pid = W.DWORD()
        U.GetWindowThreadProcessId(w,C.byref(pid))
        if pid.value == bae.process.pid and U.IsWindowVisible(w):
            U.EnumChildWindows(w, cb_child, 0)
        return True
    def child(w, data):
        text = C.create_unicode_buffer(120)
        U.GetClassNameW(w,text,120)
        if U.IsWindowVisible(w) and any(k in text.value for k in ("Chrome_WidgetWin", "Chrome_RenderWidgetHostHWND")):
            r = W.RECT()
            U.GetWindowRect(w,C.byref(r))
            if r.right-r.left>200 and r.bottom-r.top>120:
                rects.append((r.left,r.top,r.right,r.bottom))
        return True
    callback = C.WINFUNCTYPE(W.BOOL,W.HWND,W.LPARAM)
    cb_child = callback(child)
    U.EnumWindows(callback(visit),0)
    return rects


try:
    d.script("""var c=app.project.activeItem;
    for (var i=0;i<2;++i) c.layers.addSolid([0,0,i],"Color"+i,640,360,1);
    for (var i=1;i<=3;++i) c.layer(i).selected=true; c.numLayers;""")
    d.settle()
    assert len(json.loads(d.selection())["layers"]) == 3
    assert not browser(), "an unopened panel already has a browser"
    start = time.perf_counter()
    for _ in range(100):
        d.selection()
    print("100 selection reads without a panel, ms",round(1000*(time.perf_counter()-start),1),flush=True)
    bae.shot("before")
    if label == "windows":
        starts = """var c=app.project.activeItem, a=[]; for (var i=1;i<=3;++i) a.push(c.layer(i).startTime.toFixed(2)); a.sort().join(",");"""
        before = d.script(starts)
        print("Before",before,flush=True)
        assert "0.00,0.00,0.00" in before
        d.menu("Window","Extensions","Stagger")
        time.sleep(2)
        rects = until(browser,14,"browser")
        print("Browser positions",rects,flush=True)
        bae.shot("open")
        assert rects
        x,y,_,_ = rects[-1]
        click(x+50,y+18)
        time.sleep(2)
        d.settle()
        after = d.script(starts)
        print("After",after,flush=True)
        bae.shot("stagger")
        assert "0.00,0.10,0.20" in after
        press("Ctrl+Z")
        time.sleep(2)
        d.settle()
        undo = d.script(starts)
        print("After Ctrl+Z",undo,flush=True)
        bae.shot("undo")
        assert "0.00,0.00,0.00" in undo
finally:
    bae.shot("end")
    bae.process.kill()
    bae.process.wait(20)
    for line in (out / "bae.txt").read_text(encoding="utf-8", errors="ignore").splitlines():
        if "com.example.stagger" in line or "cannot open its page" in line:
            print(line[-350:])
