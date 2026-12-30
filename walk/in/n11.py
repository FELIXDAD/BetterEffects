# UU and double-clicks while the window is busy with the first: how far apart they were made counts
import threading
BUSY = "var t = Date.now(); while (Date.now() - t < %d) {} 1;"
MADE = r"""
var old = app.project.item(1); var names = ["TEXT", "OTHER"]; for (var i = app.project.numItems; i >= 1; i--) app.project.item(i).remove();
var o = app.project.items.addComp("OTHER", 640, 360, 1, 4, 25), c = app.project.items.addComp("TEXT", 640, 360, 1, 4, 25);
for (var n = 0; n < %d; n++) { var l = c.layers.addNull(); l.name = "N" + n; l.enabled = false; l.property("Position").setValueAtTime(1, [100, 100]); l.property("Position").setValueAtTime(2, [300, 200]); l.property("Opacity").setValue(50); }
c.openInViewer(); c.layers.length || c.numLayers;
"""
def made(n): r = js(MADE % n); d.view = None; time.sleep(3); print("== layers", r); d.hand.click(d.tab_of("Timeline TEXT")); time.sleep(.8)
def listed():
    names = [n[0] for n in d.panels.read()]; p = sum("· Position" in n for n in names); o = sum("· Opacity" in n for n in names)
    return "UU" if p and o else "U" if p else "other" if o else "closed"
def close():
    for i in range(4):
        if listed() == "closed": return
        time.sleep(1); press("U"); time.sleep(1.5)
    print("   does not close:", listed())
def busy(ms, after):
    def go(): time.sleep(after / 1000); t = time.time(); d.script(BUSY % ms); took.append(time.time() - t)
    took = []; t = threading.Thread(target=go); t.start(); return t, took
def none_(): js("var c = app.project.activeItem; for (var i = 1; i <= c.numLayers; i++) c.layer(i).selected = false; 1"); time.sleep(.4)
print(js("app.version")); made(12); none_()
for gap in (200, 420, 470, 620, 800):
    for ms in (0, 1200):
        close(); time.sleep(1); t, took = busy(ms, 70) if ms else (None, []); T("twicek", KEY["U"], gap)
        if t: t.join()
        time.sleep(1.5); got = listed(); want = "UU" if gap < 500 else "closed"; print("== U U", gap, "ms apart, busy for", ms, [round(x, 2) for x in took], got, "" if got == want else "WRONG")
def item(name): return next(((n[1] + n[3]) / 2, (n[2] + n[4]) / 2) for n in d.panels.read() if n[0].startswith(name) and n[3] < 500 and "Panel" not in n[0])
print([n for n in d.panels.read() if "OTHER" in n[0]][:6])
for gap in (200, 420, 620):
    for ms in (0, 1200):
        js("for (var i = 1; i <= app.project.numItems; i++) if (app.project.item(i).name == 'TEXT') app.project.item(i).openInViewer(); 1"); time.sleep(1.5)
        at = item("OTHER"); d.hand.go(at); T.ours(at); t, took = busy(ms, 70) if ms else (None, []); T("twicem", at[0], at[1], gap)
        if t: t.join()
        time.sleep(1.5); got = any(n[0].startswith("Timeline OTHER") for n in d.panels.read()); print("== double-click", gap, "ms apart, busy for", ms, [round(x, 2) for x in took], "opened" if got else "not opened", "" if got == (gap < 500) else "WRONG"); js("app.project.activeItem.name")
        press("Esc"); js("var v = app.project.activeItem; 1")
        # (its tab goes again)
        for n in range(3):
            if any(x[0].startswith("Timeline OTHER") for x in d.panels.read()): js("for (var i = 1; i <= app.project.numItems; i++) if (app.project.item(i).name == 'OTHER') { var o = app.project.item(i); o.remove(); break; } app.project.items.addComp('OTHER', 640, 360, 1, 4, 25); 1"); time.sleep(1)
            else: break
for many in (400, 1500):
    made(many); none_()
    close(); time.sleep(1); T("k", KEY["U"], 1, 0, 0); T("k", KEY["U"], 0, 0, 0); t = time.time(); d.script("1"); print("   the frame of U took about %.2f s" % (time.time() - t)); time.sleep(1)
    for gap in (120, 300, 420): close(); time.sleep(1); T("twicek", KEY["U"], gap); time.sleep(4); got = listed(); print("== U U", gap, "ms apart, really", many, "layers:", got, "" if got == "UU" else "WRONG")
shot("end", None, half=False)
