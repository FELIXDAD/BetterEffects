"""The steps written for the Mac's window, in BAE's window on Windows: python walk.py bae.exe out steps old.bae"""
import contextlib, io, json, os, re, sys, time, traceback
sys.path.insert(0, os.path.join(os.getcwd(), "tools", "windows"))
import use_mouse
import ctypes, bae_window
from bae_window import U, Bae, Input, Key, until
from press_keys import APART, VK, send
from PIL import ImageGrab

EXE, OUT, STEPS, OLD_PROJECT = (os.path.abspath(a) for a in sys.argv[1:5])
use_mouse.COMP = (640, 360)
os.makedirs(OUT, exist_ok=True)
bae = Bae(EXE, OUT, {"startup_repair.enable_home_screen": False})
until(bae.endpoint, 60, "endpoint"); bae.prepared(); bae.front(); bae.pid = bae.process.pid

def keys_down(chord):
    # (The number pad's Enter: the other one's code, from the other place.)
    names = re.findall(r"Pad[+\-*.]|PadEnter|[^+]+", chord) if chord != "+" else ["+"]
    return [("Enter", True) if n == "PadEnter" else (n, False) for n in names]
def one(name, pad, up):
    if not pad: return send(VK[name], up)
    e = Input(1, Key(0x0D, U.MapVirtualKeyW(0x0D, 0), (2 if up else 0) | 1, 0, 0)); U.SendInput(1, ctypes.byref(e), ctypes.sizeof(e)); time.sleep(.03)

class Desk(use_mouse.Mouse):
    box = None
    def tab_place(self, what): return None
d = Desk(bae, os.path.join(OUT, "picture.png"))
def press(keys):
    for chord in keys.split(" "):
        down = keys_down(chord)
        for k in down: one(*k, False)
        for k in reversed(down): one(*k, True)
    d.settle()
click0, drag0 = d.hand.click, d.hand.drag
d.hand.click = lambda *a, **k: (click0(*a, **k), d.settle()) and None
d.hand.drag = lambda *a, **k: (drag0(*a, **k), d.settle()) and None
def titles(menu):
    x, y = d.middle(f"^{menu}$", (0, 20, 700, 50)); click0((x, y)); time.sleep(1)
    names = [n[0].split("\t")[0] for w in d.menus() for n in d.inside(w)]
    one("Esc", False, False); one("Esc", False, True); time.sleep(.3); one("Esc", False, False); one("Esc", False, True); d.settle(); return names
KEY = {"U": "U"}
def until_then(t0, ms): time.sleep(max(0, t0 + ms / 1000 - time.perf_counter()))
class Sends:
    """What hand.m does on the Mac: `twicek` and `twicem` press twice, exactly so far apart."""
    def ours(self, at=None): pass
    def __call__(self, what, *a):
        if what == "menu": return ["", "", titles(a[1].split("|")[1])]
        if what == "interval": return U.GetDoubleClickTime() / 1000
        if what == "k": send(VK[a[0]], not a[1])
        if what in ("twicek", "twicem"):
            t0 = time.perf_counter(); was = []
            for i in range(2):
                until_then(t0, i * a[-1]); was.append(time.perf_counter())
                if what == "twicek": send(VK[a[0]], False); send(VK[a[0]], True)
                else: d.hand.event(2); time.sleep(.03); d.hand.event(4)
            return round((was[1] - was[0]) * 1000)
        return None
T = Sends()
menu0 = d.menu
def menu(*path):
    try: menu0(*path)
    except AssertionError as e: print("   menu", " > ".join(path), e)
d.menu = menu
bae.window_at = bae.window
def shot(name, box=None, half=True): bae.shot(name)
def grab(box=None): return ImageGrab.grab(tuple(int(b) for b in box) if box else None).convert("RGB")
G = globals()
real = sys.stdout
class Tee(io.StringIO):
    def write(self, x): real.write(x); real.flush(); return super().write(x)
for name in ["m00", "n11"]:
    print("#####", name, flush=True); began = time.time()
    src = open(os.path.join(STEPS, name + ".py"), encoding="utf-8").read()
    src = src.replace('print("window", bae.window())', "pass").replace("HiraginoSansGB-W6", "MicrosoftYaHei")
    try:
        if name == "n4":
            # (A BAE of its own, started with the old project.)
            bae.process.kill(); time.sleep(2); start = bae_window.subprocess.Popen; bae_window.subprocess.Popen = lambda a, **k: start([*a, OLD_PROJECT], **k)
            shots = bae.shots; bae = Bae(EXE, OUT, {"startup_repair.enable_home_screen": False}); bae.shots = shots; bae_window.subprocess.Popen = start; until(bae.endpoint, 60, "endpoint"); bae.prepared(); bae.front(); bae.pid = bae.process.pid
            hand = d.hand; d = Desk(bae, os.path.join(OUT, "picture.png")); d.hand, d.menu, d.tab_of = hand, menu, tab_of; menu0 = use_mouse.Mouse.menu.__get__(d); time.sleep(5); d.settle()
        exec(compile(src, name, "exec"), G)
    except BaseException: print(traceback.format_exc()[-1500:]); bae.shot("failed_" + name)
    if bae.process.poll() is not None: print("BAE ENDED", bae.process.poll()); break
    print("STEP %s %.0f s" % (name, time.time() - began), flush=True)
bae.process.kill()
