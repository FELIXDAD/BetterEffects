"""window_sizes.py <bae.exe> <out>: BAE's window in Chinese with a small project, at each UI Text Size, as it is on the screen."""
import ctypes as C, os, sys, time
from ctypes import wintypes as W
from PIL import ImageGrab
sys.path.insert(0, os.path.join(os.getcwd(), "tools", "windows"))
from bae_window import U, Bae, click, until  # noqa: E402
from press_keys import Panels, press  # noqa: E402

SIZES = [("small", 90), ("standard", 100), ("large", 125), ("extra_large", 150)]
S = 705600000
L = "/comps/Main/layers"
STAR = L + "/Star"
v3 = lambda *v: {"type": "vec3", "value": list(v)}
f = lambda v: {"type": "float", "value": v}
at = lambda attr, t, v: ("attr_set_at", dict(path=STAR, attr=attr, time=t, value=v))
animated = lambda attr: ("attr_set_animated", dict(path=STAR, attr=attr, animated=True, time=0))
STEPS = [
    ("comp_create", dict(name="Main", width=1920, height=1080, fps=30, duration=5 * S)),
    ("layer_create", dict(comp="/comps/Main", kind="solid", name="Background", color=[0.08, 0.1, 0.18, 1.0])),
    ("layer_create", dict(comp="/comps/Main", kind="shape", name="Panel", shape="rect", color=[0.2, 0.55, 0.95, 1.0], position=[1420.0, 560.0])),
    ("attr_set", dict(path=L + "/Panel/contents/Rectangle_1/contents/Rectangle_Path_1", attr="roundness", value=f(40.0))),
    ("attr_set_expression", dict(path=L + "/Panel", attr="transform:rotation", source="time * 20")),
    ("layer_create", dict(comp="/comps/Main", kind="shape", name="Star", shape="star", color=[1.0, 0.78, 0.2, 1.0], position=[420.0, 540.0])),
    animated("transform:position"), at("transform:position", 2 * S, v3(960.0, 420.0, 0.0)), at("transform:position", 4 * S, v3(1500.0, 700.0, 0.0)),
    animated("transform:scale"), at("transform:scale", 2 * S, v3(160.0, 160.0, 100.0)),
    animated("transform:rotation"), at("transform:rotation", 4 * S, f(360.0)),
    ("layer_create", dict(comp="/comps/Main", kind="text", name="Title", text="Better After Effects", font_size=96.0, position=[520.0, 220.0])),
]
OPEN = """var c; for (var i = 1; i <= app.project.numItems; i++) if (app.project.item(i).name == "Main") c = app.project.item(i);
c.openInViewer(); for (var i = 1; i <= c.numLayers; i++) c.layer(i).selected = c.layer(i).name == "Star"; c.time = 1.5; c.numLayers;"""

def picture(out, name):
    work = W.RECT(); U.SystemParametersInfoW(0x30, 0, C.byref(work), 0)
    ImageGrab.grab().crop((work.left, work.top, work.right, work.bottom)).save(os.path.join(out, name + ".png")); print("picture", name, flush=True)

exe, out = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
for size, per_cent in SIZES:
    folder = os.path.join(out, "log", size); os.makedirs(folder, exist_ok=True)
    bae = Bae(exe, folder, {"appearance.language": "zh-CN", "appearance.ui_text_size": size, "startup_repair.enable_home_screen": False})
    until(bae.endpoint, 60, "endpoint"); bae.prepared(); bae.front()
    bae.tool("selection_get")
    for name, more in STEPS:
        got = str(bae.ask("tools/call", {"name": name, "arguments": more}))
        if "rror" in got or name == "comp_create": print(name, got[:400], flush=True)
    print("open:", bae.tool("script_run", source=OPEN)[:200], flush=True); time.sleep(4)
    rows = [r for r in Panels(bae.window).read() if r[0] == "Star" or r[0].startswith("Star ")]; print("star:", rows[:6], flush=True)
    low = [r for r in rows if r[0] == "Star" and r[2] > 500]
    if low: click((low[-1][1] + low[-1][3]) / 2, (low[-1][2] + low[-1][4]) / 2); press("U"); time.sleep(2)
    U.SetCursorPos(960, 1070); time.sleep(16)
    picture(out, f"text-{per_cent}")
    if size == "standard":
        press("Ctrl+Alt+;"); time.sleep(3)
        there = [r for r in Panels(bae.window).read() if r[0] == "外观"]; print("page:", there[:3], flush=True)
        if there: click((there[0][1] + there[0][3]) / 2, (there[0][2] + there[0][4]) / 2); time.sleep(3)
        U.SetCursorPos(960, 1070); time.sleep(2); picture(out, "preferences-100")
    bae.process.kill(); bae.process.wait(); time.sleep(2)
