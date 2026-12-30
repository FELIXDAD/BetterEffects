"""Isolated Windows desktop only. Observe the actual native item and plug-in callback."""
from pathlib import Path
import os
import shutil
import sys
import time

sys.path.insert(0, "tools/windows")
from plugin_menus import Bae, Mouse, COMMAND, PANEL, in_the_menus, says_what_it_is, until, windows_called
from extension_pages import make, FIELD
from panel_checks import unsigned
from press_keys import press

exe, dll, out = map(lambda arg: Path(arg).resolve(), sys.argv[1:])
home = out / "home"
(home / "config").mkdir(parents=True)
folder = Path(make(str(home), {"blue": (10, 70, 180)}, FIELD, 270))
panel = exe.parent / "Scripts" / "ScriptUI Panels" / "Probe panel.jsx"
panel.parent.mkdir(parents=True, exist_ok=True)
panel.write_text("this.add('statictext', undefined, 'Panel ready'); this.layout.layout(true);")
plugins = out / "Plug-ins"
plugins.mkdir()
file = plugins / "stays.aex"
shutil.copy(dll, file)
says_what_it_is(str(file))
log = out / "stays.txt"
os.environ.update(BAE_AEX_PLUGIN_PATH=str(plugins), BAE_AEX_ONLY_PLUGIN_PATH="1", BAE_TEST_STAYS=str(log))
before = unsigned("1")
sys.stdout = (out / "progress.txt").open("w",encoding="utf-8",buffering=1)
bae = None
def records():
    return [s for s in log.read_text().splitlines() if s != "idle"] if log.exists() else []

def calls():
    return len([s for s in records() if s.startswith("command ")])

try:
    bae = Bae(str(exe), str(out), home=str(home))
    assert until(bae.endpoint, 90, "endpoint")
    assert until(lambda: in_the_menus(bae.window), 120, "plug-in")
    bae.front()
    mouse = Mouse(bae, "")
    bae.shot("home")
    print("before", in_the_menus(bae.window), records()[-5:])
    from bae_window import U, W
    import ctypes as C

    def bottom_item(name, tag):
        mouse.hand.click(mouse.middle("^Window$", (0, 20, 700, 50)))
        assert until(mouse.menus, 8, "visible menu")
        win = mouse.menus()[0]
        bounds = W.RECT()
        U.GetWindowRect(win, C.byref(bounds))
        def find():
            return next((r for n,*r in mouse.inside(win) if n.split("\t")[0] == name), None)
        def inside(r):
            return r and r[2] > r[0] and r[3] > r[1] and r[1] >= bounds.top and r[3] <= bounds.bottom - (12 if bounds.bottom - bounds.top > 1050 and bounds.top < 12 else 0)
        pos = find()
        if not inside(pos):
            mouse.hand.go((bounds.left+40, bounds.bottom-7))
            time.sleep(2)
            mouse.hand.go((bounds.left+40, bounds.bottom-36), 1)
            time.sleep(0.35)
            pos = find()
        print(tag, "target", pos, "bounds", bounds.top, bounds.bottom, "native state", in_the_menus(bae.window))
        if not inside(pos):
            bae.shot(tag+"-outside")
            raise RuntimeError("menu target outside screen")
        x,y = (pos[0]+pos[2])/2,(pos[1]+pos[3])/2
        mouse.hand.go((x,y))
        bae.shot(tag+"-target")
        mouse.hand.click((x,y))
        time.sleep(0.75)
        print(tag, "menu closed", not mouse.menus())

    def choose(label):
        bae.front()
        n = calls()
        bottom_item(COMMAND, label)
        ok = until(lambda: calls() > n, 12, None)
        print(label, "before", n, "after", calls(), "state", in_the_menus(bae.window), "plugin", records()[-7:], "window", bool(windows_called(PANEL)))
        bae.shot(label)
        if not ok:
            press("Esc")
        return ok
    first = choose("first")
    again = choose("again")
    if first and again:
        for state in ("off", "on"):
            log.with_suffix("." + state).touch()
            assert until(lambda: state in records(), 12, "plug-in ready")
            synced = until(lambda: (in_the_menus(bae.window) or (None,None,None))[2] == (state == "on"), 4, None)
            print("idle change", state, "synced", synced, "before redraw", in_the_menus(bae.window))
            if not synced and state == "off":
                bae.front()
                mouse.hand.go((400,240))
                time.sleep(2)
                print("after mouse", in_the_menus(bae.window))
        if choose("reenabled"):
            choose("close")
    bae.front()
    mouse.menu("Window", "Extensions", "Cover blue")
    cep = until(lambda: (folder / "blue.txt").exists(), 35, None)
    bae.shot("extension")
    after = choose("after")
    bae.front()
    bottom_item("Probe panel.jsx","panel")
    panel_ready = until(lambda: mouse.rects("^Panel ready$"), 15, None)
    bae.shot("script")
    print("RESULT home", first, "repeat", again, "CEP", cep, "after", after, "script", bool(panel_ready))
    (out / "result.txt").write_text(str((first, again, cep, after, bool(panel_ready))))
    assert first and again and after and cep and panel_ready
finally:
    if bae:
        bae.shot("last")
        bae.process.kill()
        bae.process.wait()
        bae.log.close()
    unsigned(before)
