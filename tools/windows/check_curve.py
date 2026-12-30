"""The packaged ease curve, persistent settings and undo in a real window."""
import ctypes as C
import json
import os
from pathlib import Path
import subprocess
from PIL import ImageGrab
from plugin_market import installed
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
exe = os.path.abspath(sys.argv[1])
sample = Path("work/ease-curve").resolve()
plugin = "com.example.ease-curve"
file = sample / "bae-plugin.toml"
file.write_text(file.read_text().replace('host = ">=0.2.14"', 'host = ">=0.2.13"'))
env = {**os.environ,"BAE_HOME":str(home)}
cmd = [exe,"plugin","install",str(sample),"--json"]
ask = subprocess.run(cmd,env=env,capture_output=True,text=True)
print("Local install",ask.returncode,ask.stdout[-600:],ask.stderr[-300:],flush=True)
assert ask.returncode == 3
subprocess.run(cmd+["--approve",json.loads(ask.stdout)["approval"]],env=env,check=True)
settings = home / "data/plugin-data" / plugin / "settings.json"
base = 'var l=app.project.activeItem.layer(1), p=l.property("Transform").property("Scale"); '
probe = base + 'p.keyOutInterpolationType(1)==KeyframeInterpolationType.BEZIER && p.keyInInterpolationType(2)==KeyframeInterpolationType.BEZIER ? "both eased" : "straight";'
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


def button(box):
    x,y,r,b = box
    image = ImageGrab.grab().crop(box).convert("RGB")
    pixels = image.load()
    # Longest full row in the blue Apply button, excluding the thin curve.
    for j in range(b-y-1,0,-1):
        run = 0
        for i in range(0,(r-x)//2):
            run = run+1 if pixels[i,j] == (130,202,255) else 0
            if run > 42:
                return x+i-18,y+j-6
    return None

for visit in (1,2):
    folder = out / str(visit)
    folder.mkdir(exist_ok=True)
    bae,d = ready(exe,str(folder),home=str(home))
    try:
        assert installed(bae,plugin)
        print(d.script(base+"""l.selected=true;
            p.setValueAtTime(0,[100,100]); p.setValueAtTime(2,[200,50]);
            p.setSelectedAtKey(1,true);p.setSelectedAtKey(2,true);p.numKeys;"""),flush=True)
        d.settle()
        chosen = json.loads(d.selection())["keyframes"]
        print("keys",chosen,flush=True)
        assert len(chosen)==2
        if not browser():
            d.menu("Window","Extensions","Ease Curve")
        rects = until(browser,16,"browser")
        print(rects,flush=True)
        assert rects
        box = rects[-1]
        point = until(lambda:button(box),10,"Apply")
        bae.shot("opened")
        assert point
        x,y,r,b = box
        if visit == 1:
            w = r-x-24
            h = max(94,min(b-y-116,360))
            d.hand.drag((x+12+.636*w,y+12+.133*h),(x+12+.77*w,y+12+.08*h))
            assert until(settings.exists,8,"persisted settings")
            changed = json.loads(settings.read_text())
            print("Stored handles", changed,flush=True)
            assert changed[2]>.7 and changed[3]>1
        else:
            assert json.loads(settings.read_text()) == changed
        d.settle()
        bae.shot("curve")
        assert "straight" in d.script(probe)
        click(*point)
        time.sleep(2)
        d.settle()
        bae.shot("applied")
        print("Easing",d.script(probe),flush=True)
        assert "both eased" in d.script(probe)
        speed = d.script(base+'p.keyInTemporalEase(2)[0].speed.toFixed(2);')
        print("In speed",speed,flush=True)
        if visit == 1:
            original = speed
        else:
            assert original == speed
        press("Ctrl+Z")
        time.sleep(2)
        d.settle()
        bae.shot("undo")
        assert "straight" in d.script(probe)
        if visit == 2:
            bae.front()
            d.open_market()
            d.push("^Installed$")
            d.push(r"^Remove\.\.\. Ease Curve$")
            bae.shot("remove-default")
            d.push("^Delete settings too$")
            bae.shot("remove-checked")
            d.push("^Remove Ease Curve$")
            assert until(lambda:not installed(bae,plugin) and not settings.exists(),18,"erased settings")
            bae.shot("removed")
        print("Visit", visit, "passed", flush=True)
    finally:
        bae.shot("last")
        try:
            d.script("app.project.close(CloseOptions.DO_NOT_SAVE_CHANGES);app.quit();1")
            bae.process.wait(20)
        except Exception:
            bae.process.kill()
            bae.process.wait(20)
        bae.log.close()
