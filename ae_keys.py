from pathlib import Path
import sys, time, os, json, ctypes as C
sys.path.insert(0,"tools/windows")
from bae_window import Bae, click, until, U, W
from press_keys import Panels, press
assert os.environ.get("GITHUB_ACTIONS")=="true"
out=Path(sys.argv[2]).resolve()
os.environ.update(BAE_LANG="en",BAE_AEX_ONLY_PLUGIN_PATH="1",BAE_AEX_PLUGIN_PATH=str(out/"empty"))
b=Bae(str(Path(sys.argv[1]).resolve()),str(out),{"startup_repair.enable_home_screen":False,"memory_cpu.performance_level_asked":True,"appearance.language":"en"})
def log():
    return (out/"bae.txt").read_text(encoding="utf-8",errors="replace")
try:
    assert until(b.endpoint,60,"endpoint")
    b.prepared(70)
    b.front()
    p=Panels(b.window)
    p.read()
    print(b.tool("script_run",source='var c=app.project.items.addComp("Copy",640,360,1,5,30);var l=c.layers.addSolid([0.11,0.28,0.42],"Demo",320,180,1,5);c.openInViewer();l.selected=true;c.name;'))
    time.sleep(3)
    def row():
        return next((r for name,*r in p.read() if name.startswith("Layer 1 ") and name.endswith("Demo”")),None)
    r=until(row,12,"layer")
    if not r: print("UIA", [n for n in p.read() if "Demo" in n])
    assert r
    a,t,c,d=r
    click((a+c)//2,(t+d)//2)
    time.sleep(1)
    selection=json.loads(b.tool("selection_get"))["layers"]
    print("Selection",selection)
    assert len(selection)==1 and U.GetForegroundWindow()==b.window
    def menu():
        h=None
        while True:
            h=U.FindWindowExW(None,h,"#32768",None)
            if not h:
                return False
            pid=W.DWORD()
            U.GetWindowThreadProcessId(W.HWND(h),C.byref(pid))
            if pid.value==b.process.pid and U.IsWindowVisible(W.HWND(h)):
                return True
    b.shot("selection")
    i=len(log())
    press("Alt+Shift+E")
    result=until(lambda: "motion.edit.copy_to_after_effects: After Effects is not open." in log()[i:],12,"closed application notice")
    b.shot("after-key")
    print("Result",result,log()[i:][-1000:])
    print("menu opened by shortcut",menu())
    assert result and not menu()
    press("Alt+E")
    assert until(menu,5,"Edit with Alt+E")
    b.shot("bare-alt-e")
    press("Esc Esc")
finally:
    b.process.kill()
    b.process.wait()
