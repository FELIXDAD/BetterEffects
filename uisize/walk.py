"""walk.py: floating panels as windows of their own, on two screens, as a person uses them (hosted Windows only).
    python walk.py <repo> <bae.exe> <out> <first scale> <second scale> [parts,with,commas]"""
import ctypes as C, json, os, re, subprocess, sys, time, traceback
from ctypes import wintypes as W
REPO, EXE, OUT = map(os.path.abspath, sys.argv[1:4]); ONE, TWO = int(sys.argv[4]), int(sys.argv[5])
PARTS = sys.argv[6].split(",") if len(sys.argv) > 6 else None
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(REPO, "tools", "windows")]
from bae_window import U, Bae, Results, until  # noqa: E402
from press_keys import Panels, press, send, VK  # noqa: E402
from use_mouse import Hand, Mouse  # noqa: E402
from scales import scale, displays  # noqa: E402
import text_size  # noqa: E402
from PIL import Image, ImageChops, ImageDraw, ImageGrab  # noqa: E402
os.makedirs(OUT, exist_ok=True)
if os.environ.get("OLD") == "1": os.environ["BAE_NATIVE_FLOATING"] = "1"  # a build in which they are not windows of their own by themselves
VX, VY, VW, VH = (U.GetSystemMetrics(i) for i in (76, 77, 78, 79))
def put(self, x, y):
    self.event(0xC001, x=round((x - VX) * 65535 / (VW - 1)), y=round((y - VY) * 65535 / (VH - 1))); self.at = (x, y)
Hand.put = put
R, N = Results(), [0]
def grab(box=None): return ImageGrab.grab(bbox=box, all_screens=True).convert("RGB")
def shot(name):
    N[0] += 1; grab().save(os.path.join(OUT, f"{N[0]:02}_{name}.png"))
def rect(w):
    r = W.RECT(); U.GetWindowRect(W.HWND(w), C.byref(r)); return r.left, r.top, r.right, r.bottom
def client(w):
    r, p = W.RECT(), W.POINT(0, 0); U.GetClientRect(W.HWND(w), C.byref(r)); U.ClientToScreen(W.HWND(w), C.byref(p)); return p.x, p.y, p.x + r.right, p.y + r.bottom
def dpi(w): return U.GetDpiForWindow(W.HWND(w)) * 100 // 96
def klass(w):
    b = C.create_unicode_buffer(99); U.GetClassNameW(W.HWND(w), b, 99); return b.value

found_first = Bae.find
def find(self):
    """The main window: the one no other owns. (Started again with a large floating window, that was taken for it.)"""
    found = []
    def each(w, _):
        pid = W.DWORD(); U.GetWindowThreadProcessId(w, C.byref(pid)); r = rect(w)
        if pid.value == self.process.pid and U.IsWindowVisible(w) and r[2] - r[0] > 500 and not U.GetWindow(W.HWND(w), 4): found.append(w)
        return True
    U.EnumWindows(C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)(each), 0); return found[0] if found else None
Bae.find = find

PAGE = """<body style="margin:0;background:#000"><div style="position:absolute;left:20px;top:20px;width:100px;height:100px;background:#f00" onmousedown="this.style.background='#0f0'"></div>
<input id=i style="position:absolute;left:20px;top:130px;width:100px;height:22px;background:#fff" oninput="if(this.value=='abc')document.getElementById('d').style.background='#00f'"><div id=d style="position:absolute;left:140px;top:20px;width:100px;height:100px;background:#444"></div></body>"""
PANEL = """(function (me) { var w = me instanceof Panel ? me : new Window("palette", "Walk", undefined, {resizeable: true}); w.orientation = "column"; w.alignChildren = ["fill", "top"];
var b = w.add("button", undefined, "Press it"); b.onClick = function () { app.project.items.addFolder("pressed"); }; var e = w.add("edittext", undefined, "field"); e.onChange = function () { app.project.items.addFolder("said " + e.text); };
w.layout.layout(true); w.onResizing = w.onResize = function () { this.layout.resize(); }; if (w instanceof Window) w.show(); })(this);"""
def guests_in(home):
    """A BAE's folder with an extension and a script's panel in it."""
    import shutil
    shutil.rmtree(home, ignore_errors=True); os.makedirs(os.path.join(home, "config")); text_size.PAGE = PAGE
    if not HERE_ONLY: text_size.install(home)  # (it tells this computer to load extensions that are not signed)
    folder = os.path.join(home, "data", "Scripts", "ScriptUI Panels"); os.makedirs(folder, exist_ok=True); open(os.path.join(folder, "Walk.jsx"), "w").write(PANEL)

class Walk:
    def start(self, home=None, **env):
        os.environ.update(env)
        settings = None if home else {"appearance.language": "en", "startup_repair.enable_home_screen": False, **({"appearance.ui_text_size": os.environ["TEXT"]} if os.environ.get("TEXT") else {})}
        if home is None: home = os.path.join(OUT, "home"); guests_in(home)
        self.bae = Bae(EXE, OUT, settings, home=home, log="info"); until(self.bae.endpoint, 60, "endpoint"); self.bae.prepared(120)
        self.bae.front(); self.d = Mouse(self.bae, PICTURE); self.hand = self.d.hand; self.read = {}
        # The scale in here is the main window's; places in it are where the default workspace has them.
    def floats(self):
        found = []
        def each(w, _):
            pid = W.DWORD(); U.GetWindowThreadProcessId(w, C.byref(pid)); r = rect(w)
            if pid.value == self.bae.process.pid and w != self.bae.window and U.IsWindowVisible(w) and r[2] - r[0] > 60 and klass(w) != "#32768": found.append(w)
            return True
        U.EnumWindows(C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)(each), 0); return found
    def names(self, w):
        p = self.read.setdefault(w, Panels(w)); return [n for n in p.read() if n[3] > n[1] and n[4] > n[2]]
    def of(self, name):
        """The floating window that has something of this name."""
        for w in self.floats():
            if any(n[0] == name for n in self.names(w)): return w
    def tab(self, name, w=None):
        found = [n for n in (self.names(w) if w else self.d.panels.read()) if n[0] == name and n[3] > n[1]]
        assert found, f"no tab {name}: {[n[0] for n in (self.names(w) if w else self.d.panels.read())][:60]}"
        _, l, t, r, b = min(found, key=lambda n: (n[3] - n[1]) * (n[4] - n[2])); return (l + r) / 2, (t + b) / 2
    def find(self, pattern, w=None, last=False):
        found = [n for n in (self.names(w) if w else self.d.panels.read()) if re.search(pattern, n[0]) and n[3] > n[1]]
        assert found, f"nothing like {pattern}: {[n[0] for n in (self.names(w) if w else self.d.panels.read())][:80]}"
        _, l, t, r, b = found[-1 if last else 0]; return (l + r) / 2, (t + b) / 2
    def still(self, w, seconds=2.5):
        """Where a window is again and again: everything it was."""
        seen, end = [], time.time() + seconds
        while time.time() < end:
            r = rect(w)
            if not seen or seen[-1] != r: seen.append(r)
            time.sleep(0.02)
        return seen
    def drag(self, a, b, **k): self.hand.drag(a, b, **k); time.sleep(1.5); self.d.settle()
    def undock(self, name, to):
        self.drag(self.tab(name), to, hold=1.0); w = until(lambda: self.of(name), 15, None); assert w, f"{name} is in no window of its own; there are {[rect(f) for f in self.floats()]}"; return w
    def script(self, s): return self.d.script(s)

T = Walk(); PICTURE = os.path.join(OUT, "Picture.png"); im = Image.new("RGB", (120, 90), (200, 160, 40)); ImageDraw.Draw(im).ellipse((20, 10, 90, 80), fill=(40, 60, 200)); im.save(PICTURE)
HERE_ONLY = os.environ.get("REAL_DESK") == "1"  # somebody's computer: its screens stay as they are, and whoever takes the mouse ends this
def monitors():
    found = []
    def each(m, *_):
        class Info(C.Structure): _fields_ = [("size", W.DWORD), ("r", W.RECT), ("work", W.RECT), ("flags", W.DWORD)]
        i = Info(C.sizeof(Info)); U.GetMonitorInfoW(W.HMONITOR(m), C.byref(i)); found.append((i.flags & 1, (i.r.left, i.r.top, i.r.right, i.r.bottom))); return True
    U.EnumDisplayMonitors(None, None, C.WINFUNCTYPE(W.BOOL, W.HMONITOR, W.HDC, C.POINTER(W.RECT), W.LPARAM)(each), 0); return [r for _, r in sorted(found, key=lambda f: (-f[0], f[1]))]
S1, S2 = (monitors() + [(1920, 0, 3840, 1080)])[:2]
def at(x, y):
    """A place given for two screens of 1920 x 1080 side by side."""
    s, x = (S2, x - 1920) if x >= 1920 else (S1, x); k = min((s[2] - s[0]) / 1920, (s[3] - s[1]) / 1080); return s[0] + x * (s[2] - s[0]) / 1920, s[1] + y * k
if HERE_ONLY:
    mine, last = Hand.put, [None]
    def guarded(self, x, y):
        p = W.POINT(); U.GetCursorPos(C.byref(p))
        if last[0] and max(abs(p.x - last[0][0]), abs(p.y - last[0][1])) > 6: print("RESULT --   somebody moved the mouse: stopped", flush=True); T.bae.process.kill(); os._exit(3)
        mine(self, x, y); time.sleep(0.004); U.GetCursorPos(C.byref(p)); last[0] = (p.x, p.y)
    Hand.put = guarded
def inside(r, s): return r[0] >= s[0] - 12 and r[1] >= s[1] - 12 and r[2] <= s[2] + 12 and r[3] <= s[3] + 12
STEPS = []
def step(f): STEPS.append(f); return f

@step
def out_and_back():
    """a panel to the second screen, moved there, and docked again"""
    to = at(2500, 320); w = T.undock("Effects & Presets", to); r = rect(w); shot("undocked")
    R.add(inside(r, S2) and r[0] <= to[0] <= r[2] and r[1] - 5 <= to[1] <= r[3], f"undocked onto screen 2: let go at {to}, the window is {r}, at {dpi(w)} %")
    R.add(dpi(w) == TWO, f"it is drawn at {dpi(w)} %, the screen at {TWO} %")
    seen = T.still(w); R.add(len(seen) == 1, f"it stays there: {seen[:6]}")
    a = T.tab("Effects & Presets", w); to = (a[0] + 500, a[1] + 300); T.drag(a, to, hold=1.0); w = T.of("Effects & Presets"); r2 = rect(w)
    off = r2[0] - r[0] - 500, r2[1] - r[1] - 300
    R.add(max(map(abs, off)) <= 4, f"dragged by its tab by 500, 300 it is {off} from there: {r2}"); shot("moved")
    a = T.tab("Effects & Presets", w); T.drag(a, at(900, 500), hold=1.2); shot("docked again")
    R.add(T.of("Effects & Presets") is None, f"dropped on the Composition panel it is docked; windows left: {[rect(f) for f in T.floats()]}")

@step
def together():
    """several panels in one window, and apart"""
    w = T.undock("Align", at(2400, 300)); r = rect(w); mid = ((r[0] + r[2]) / 2, (r[1] + r[3]) / 2 + 30)
    T.drag(T.tab("Audio"), mid, hold=1.2); shot("two in one"); names = [n[0] for n in T.names(T.of("Align"))]
    R.add(T.of("Audio") is not None and T.of("Audio") == T.of("Align"), f"Audio dropped onto Align's window is in it: {names[:14]}")
    w = T.of("Audio") or T.of("Align")
    if T.of("Audio") == T.of("Align"):
        T.drag(T.tab("Audio", w), at(3400, 700), hold=1.0); shot("apart")
        R.add(T.of("Audio") not in (None, T.of("Align")), f"dragged out again Audio has a window of its own: {[(rect(f), dpi(f)) for f in T.floats()]}")
    for name in ("Align", "Audio"):
        w = T.of(name)
        if w: T.drag(T.tab(name, w), at(900, 500), hold=1.2)
    R.add(not T.floats(), f"both docked again: {[rect(f) for f in T.floats()]}"); shot("all docked")

def edges(w, what=""):
    for edge, where, by in (("right", lambda r: (r[2] - 3, (r[1] + r[3]) / 2), (180, 0)), ("bottom", lambda r: ((r[0] + r[2]) / 2, r[3] - 3), (0, 120)),
                         ("left", lambda r: (r[0] + 3, (r[1] + r[3]) / 2), (-150, 0)), ("top", lambda r: ((r[0] + r[2]) / 2, r[1] + 2), (0, -90)), ("corner", lambda r: (r[2] - 4, r[3] - 4), (-120, -80))):
        r = rect(w); a = where(r); T.hand.drag(a, (a[0] + by[0], a[1] + by[1]), hold=0.4); seen = T.still(w); now = seen[-1]
        i = {"right": (2,), "bottom": (3,), "left": (0,), "top": (1,), "corner": (2, 3)}[edge]; good = all(abs(now[k] - r[k] - by[k % 2]) <= 4 for k in i) and all(abs(now[k] - r[k]) <= 1 for k in range(4) if k not in i)
        R.add(good and len(seen) == 1, f"{what}{edge} edge by {by}: {r} -> {now}" + (f", and it went on: {seen[:6]}" if len(seen) > 1 else ""))

@step
def sizes():
    """all four edges, the caption, and nothing that jumps"""
    w = T.undock("Effects & Presets", at(2600, 400)); edges(w)
    r = rect(w); a = ((r[0] + r[2]) / 2 - 20, r[1] + 12); T.hand.drag(a, (a[0] + 120, a[1] + 60), hold=0.4); seen = T.still(w); now = seen[-1]
    R.add(len(seen) == 1 and abs(now[0] - r[0] - 120) <= 4 and abs(now[1] - r[1] - 60) <= 4, f"moved by its caption by 120, 60: {r} -> {now}; {len(seen)} places afterwards"); shot("sized")
    if ONE != TWO:
        size = lambda r, p: ((r[2] - r[0]) * 100 / p, (r[3] - r[1]) * 100 / p)
        before = size(client(w), dpi(w)); r = rect(w); a = ((r[0] + r[2]) / 2 - 20, r[1] + 12); T.hand.drag(a, at(700, 300), hold=0.6); seen = T.still(w); shot("caption to screen 1")
        R.add(dpi(w) == ONE and len(seen) == 1 and max(abs(p - q) for p, q in zip(before, size(client(w), dpi(w)))) <= 3, f"by its caption to screen 1: {dpi(w)} %, contents {before} -> {size(client(w), dpi(w))} points, at {seen[-1]}, {len(seen)} places")
        r = rect(w); a = ((r[0] + r[2]) / 2 - 20, r[1] + 12); T.hand.drag(a, at(2700, 300), hold=0.6); seen = T.still(w)
        R.add(dpi(w) == TWO and len(seen) == 1 and max(abs(p - q) for p, q in zip(before, size(client(w), dpi(w)))) <= 3, f"and back to screen 2: {dpi(w)} %, contents {size(client(w), dpi(w))} points, at {seen[-1]}, {len(seen)} places")

def quit_bae():
    U.PostMessageW(W.HWND(T.bae.window), 0x10, 0, None)
    for _ in range(40):
        if T.bae.process.poll() is not None: return True
        time.sleep(0.5)
        try:
            at = [n for n in T.d.panels.read() if n[0] in ("Don't Save", "Don’t Save")]
            if at: T.hand.click(((at[0][1] + at[0][3]) / 2, (at[0][2] + at[0][4]) / 2))
        except Exception: pass
    shot("does not quit"); T.bae.process.kill(); return False

@step
def again():
    """closed and started again; then without the second screen"""
    w = T.of("Effects & Presets") or T.undock("Effects & Presets", at(2600, 400)); r = rect(w)
    R.add(quit_bae(), "BAE quits"); T.start(home=T.bae.home); w = until(lambda: T.of("Effects & Presets"), 20, None); shot("started again")
    R.add(bool(w) and max(abs(a - b) for a, b in zip(rect(w), r)) <= 2, f"started again: {r} -> {w and rect(w)}, at {w and dpi(w)} %")
    if HERE_ONLY: scene(); return
    quit_bae(); second(False); time.sleep(4); T.start(home=T.bae.home); w = until(lambda: T.of("Effects & Presets"), 20, None); shot("without screen 2")
    if os.environ.get("OLD") == "1": R.add(bool(w) and rect(w)[0] < 1880 and rect(w)[2] > 60 and -10 <= rect(w)[1] < 1040, f"without the second screen it is at {w and rect(w)}")
    else:
        there = [n for n in T.d.panels.read() if n[0] == "Effects & Presets" and n[3] > n[1]]
        R.add(not T.floats() and any(n[1] >= -4 and n[2] >= -4 and n[3] <= S1[2] and n[4] <= S1[3] for n in there), f"with one screen it is in the main window: {there}, windows {[rect(f) for f in T.floats()]}")
    quit_bae(); second(True); time.sleep(4); T.start(home=T.bae.home); w = until(lambda: T.of("Effects & Presets"), 20, None); shot("with it again")
    R.add(bool(w), f"with the second screen again it is a window of its own: {[(rect(f), dpi(f)) for f in T.floats()]}"); scene()

def second(on):
    """The second screen taken away, or given back, as pulling its cable does."""
    exe = os.environ.get("IDD"); print("second screen", on, subprocess.run([exe, "enableidd", "1" if on else "0"], cwd=os.path.dirname(exe), capture_output=True, text=True).returncode, flush=True)
    time.sleep(6)
    if on:
        subprocess.run([sys.executable, os.path.join(HERE, "place_second.py")]); time.sleep(3); setscales()
    print("screens:", list(displays()), U.GetSystemMetrics(78), flush=True)

def setscales():
    there = list(displays())
    for name, p in zip(there, (ONE, TWO)):
        if scale(name=name) != p: scale(p, name); time.sleep(4)
    print("scales:", {n: scale(name=n) for n in there}, flush=True)

def scene(): T.d.scene(); time.sleep(3); T.d.settle()
def position():
    m = re.search(r'"result":\s*"?([^"}]*)', T.script('var c=null; for (var i=1;i<=app.project.numItems;i++) if (app.project.item(i).name=="MOUSE") c=app.project.item(i); var l=c.layer("Blue"); l.property("Transform").property("Opacity").value.toFixed(1) + "/" + l.property("Effects").numProperties + "/" + c.numLayers + "/" + c.layer("Red").property("Effects").property(1).property(1).value.toFixed(1);')); return m and m.group(1)

@step
def work():
    """typing, numbers, keys, menus, colours, effects and items in a floating window"""
    if T.of("Effects & Presets") is None: T.undock("Effects & Presets", at(2500, 300))
    fx = T.of("Effects & Presets")
    # A search typed into the floating window, and the effect dragged into the main window's timeline.
    names = [n[0] for n in T.names(fx)]; print("effects names:", names[:40], flush=True)
    r = client(fx); s = dpi(fx) / 100; T.hand.click((r[0] + 90 * s, r[1] + 40 * s)); 
    for ch in "tint": press(ch.upper()); time.sleep(0.1)
    T.d.settle(); shot("search typed"); found = [n for n in T.names(fx) if n[0] == "Tint" or n[0].startswith("Tint")]
    R.add(bool(found), f"“tint” typed into the floating window finds it: {[n[0] for n in T.names(fx)][:20]}")
    before = position()
    if found:
        n = found[-1]; T.drag((n[1] + 40 * s, (n[2] + n[4]) / 2), T.d.layer("Blue"), hold=1.0); now = position(); shot("effect dropped")
        R.add(now and before and now.split("/")[1] == str(int(before.split("/")[1]) + 1), f"the effect dragged onto a layer in the main window: {before} -> {now}")
        press("Ctrl+Z"); T.d.settle(); R.add(position() == before, f"Ctrl+Z takes it back: {position()}")
    T.drag(T.tab("Effects & Presets", fx), at(3500, 700), hold=0.8)

@step
def effect_controls():
    T.d.ready('c.layer("Red").selected = true'); T.d.menu("Window", "Effect Controls"); T.d.settle()
    name = next((n[0] for n in T.d.panels.read() if n[0].startswith("Effect Controls")), None); print("effect controls tab:", name, flush=True)
    w = T.undock(name, at(2350, 260)); r = rect(w); shot("effect controls out"); print([(n[0], n[1:]) for n in T.names(w)][:60], flush=True)
    before = position(); x, y = T.find(r"^Brightness$", w); s = dpi(w) / 100
    value = [n for n in T.names(w) if n[1] > x and n[2] <= y <= n[4] and re.search(r"-?\d", n[0])]; print("values:", value[:5], flush=True)
    spot = ((value[0][1] + value[0][3]) / 2, (value[0][2] + value[0][4]) / 2) if value else (x + 130 * s, y)
    T.hand.click(spot); T.d.settle(); press("Ctrl+A"); press("3"); press("7"); press("Enter"); T.d.settle(); now = position(); shot("a number typed")
    R.add(bool(now) and now.endswith("/37.0"), f"37 typed into Brightness: {before} -> {now}")
    press("Ctrl+Z"); T.d.settle(); R.add(position() == before, f"Ctrl+Z with the floating window in front: {position()}")
    T.hand.drag(spot, (spot[0] + 60, spot[1]), hold=0.4); T.d.settle(); now = position(); R.add(now != before, f"the number dragged: {before} -> {now}"); press("Ctrl+Z"); T.d.settle()
    # Keys of the main window.
    lines = lambda: [n[0] for n in T.d.panels.read() if "“Red” · Position" in n[0]]
    was = lines(); press("U"); T.d.settle(); R.add(bool(lines()) != bool(was), f"U with the floating window in front: {len(was)} rows of Position -> {len(lines())}"); shot("u")
    # Space: the picture in the main window moves.
    look = lambda: grab((*map(int, at(400, 120)), *map(int, at(1500, 700)))); T.d.ready('c.layer("Red").selected = true', at=0.9); U.SetForegroundWindow(W.HWND(w)); T.hand.click(((r[0] + r[2]) / 2, rect(w)[3] - 30)); time.sleep(1); a = look(); press("Space"); time.sleep(4); b, k = look(), []
    for _ in range(12): k.append(look()); time.sleep(0.25)
    moving = sum(1 for p, q in zip(k, k[1:]) if ImageChops.difference(p, q).getbbox()); press("Space"); time.sleep(1.5); p = look(); time.sleep(1); q = look()
    R.add(moving >= 2 and not ImageChops.difference(p, q).getbbox(), f"Space plays ({moving} of 11 pictures are others) and stops")
    # A menu of a right click, closed by Esc; a colour picked from the main window.
    x, y = T.find(r"^Fill$|^Brightness & Contrast", w); a = grab(); T.hand.click((x, y), button="right"); time.sleep(2); shot("right click"); b = grab(); press("Esc"); time.sleep(1.5); c = grab()
    R.add(bool(ImageChops.difference(a.crop(S2), b.crop(S2)).getbbox()), f"a right click opens its menu: {ImageChops.difference(a.crop(S2), b.crop(S2)).getbbox()}")
    d = ImageChops.difference(b.crop(S2), c.crop(S2)).getbbox(); R.add(bool(d), "Esc closes it")
    color = 'var c=null; for (var i=1;i<=app.project.numItems;i++) if (app.project.item(i).name=="MOUSE") c=app.project.item(i); c.layer("Red").property("Effects").property("ADBE Fill").property(3).value.slice(0,3).join(",")'
    drop = [n for n in T.names(w) if re.search("(?i)eyedropper|color.*pick|pick.*color", n[0])]; print("droppers:", drop, "colour", T.script(color)[-120:], flush=True)
    if drop:
        n = drop[-1]; T.hand.click(((n[1] + n[3]) / 2, (n[2] + n[4]) / 2)); time.sleep(1.5); T.hand.click(T.d.comp(300, 230)); T.d.settle(); shot("colour picked"); print("colour after:", T.script(color)[-120:], flush=True)

@step
def project_panel():
    w = T.undock("Project", at(2300, 420)); shot("project out"); before = position(); n = next(n for n in T.names(w) if n[0] == "Picture"); s = dpi(w) / 100
    T.drag((n[1] + 40 * s, (n[2] + n[4]) / 2), T.d.layer("Red"), hold=1.0); now = position(); shot("item dropped")
    R.add(int(now.split("/")[2]) == int(before.split("/")[2]) + 1, f"an item dragged from the floating Project panel into the timeline: {before} -> {now}"); press("Ctrl+Z"); T.d.settle()
    n = next(n for n in T.names(w) if n[0] == "Picture"); T.drag(T.d.layer("Green"), ((n[1] + n[3]) / 2, n[4] + 60)); print("a layer dragged into the project:", position(), flush=True)

@step
def front_and_back():
    """minimized, covered, another program in front"""
    n = len(T.floats()); print("windows:", [(rect(f), dpi(f)) for f in T.floats()], flush=True); was = sorted(rect(f) for f in T.floats())
    U.ShowWindow(W.HWND(T.bae.window), 6); time.sleep(3); shot("minimized"); R.add(not T.floats(), f"minimized: {len(T.floats())} of {n} windows are still there")
    U.ShowWindow(W.HWND(T.bae.window), 9); time.sleep(4); R.add(sorted(rect(f) for f in T.floats()) == was, f"restored: {sorted(rect(f) for f in T.floats())}, was {was}"); shot("restored")
    pad = subprocess.Popen(["notepad.exe"]); note = until(lambda: U.FindWindowW("Notepad", None), 15, None)
    if note:
        U.MoveWindow(W.HWND(note), *map(int, at(2000, 60)), 1700, 900, True); U.SetForegroundWindow(W.HWND(note)); T.hand.click(at(2600, 75)); time.sleep(2); shot("notepad in front")
        over = [f for f in T.floats() if U.GetWindow(W.HWND(note), 0)]
        order, w = [], U.GetTopWindow(None)
        while w: order.append(w); w = U.GetWindow(W.HWND(w), 2)
        R.add(all(order.index(note) < order.index(f) for f in T.floats()), "another program in front is above the floating windows")
        U.PostMessageW(W.HWND(note), 0x10, 0, None); time.sleep(1)
    T.bae.front(); time.sleep(2); order, w = [], U.GetTopWindow(None)
    while w: order.append(w); w = U.GetWindow(W.HWND(w), 2)
    R.add(all(order.index(f) < order.index(T.bae.window) for f in T.floats()), "BAE in front again: its windows are above the main one"); pad.kill(); shot("bae in front")

@step
def flashes():
    """what is on the screen while a panel comes out and goes back: no picture that is black or white"""
    def watch(do, box):
        import threading
        seen, on = [], [True]
        def run():
            while on[0]: seen.append((time.time(), grab(box).resize((192, 108))))
        t = threading.Thread(target=run); t.start(); do(); time.sleep(1); on[0] = False; t.join(); return seen
    def odd(seen):
        bad = []
        for (_, a), (when, b), (_, c) in zip(seen, seen[1:], seen[2:]):
            # Another picture than the one before and the one after, which are alike: it flashed.
            d = lambda p, q: sum(i * n for i, n in enumerate(ImageChops.difference(p, q).convert("L").histogram())) / (192 * 108)
            if d(a, b) > 6 and d(b, c) > 6 and d(a, c) < 2: bad.append((round(when - seen[0][0], 2), round(d(a, b), 1), b))
        return bad
    for f in list(T.floats()):
        pass
    name = "Align" if T.of("Align") is None else "Audio"; seen = watch(lambda: T.hand.drag(T.tab(name), at(2500, 500), hold=1.0), S1); bad = odd(seen)
    for i, (_, _, p) in enumerate(bad[:4]): p.resize((960, 540)).save(os.path.join(OUT, f"flash_{i}.png"))
    R.add(not bad, f"while {name} comes out: {len(seen)} pictures of the main window, {len(bad)} flash {[b[:2] for b in bad[:5]]}")
    w = T.of(name)
    if w:
        seen = watch(lambda: T.hand.drag(T.tab(name, w), at(3000, 700), hold=0.6), S2); bad = odd(seen); print("moved:", len(seen), [b[:2] for b in bad[:5]], "(the window passing over a place counts)", flush=True)
        for i, (_, _, p) in enumerate(bad[:4]): p.resize((960, 540)).save(os.path.join(OUT, f"flash_move_{i}.png"))

@step
def extension():
    """an extension's page in a window on the second screen: clicked, typed into, made larger, docked"""
    was = set(T.floats()); T.d.menu("Window", "Extensions", "Sizes"); box = until(lambda: text_size.square(text_size.RED), 60, None); shot("extension opened"); print("page:", box, "windows:", [(rect(f), dpi(f)) for f in T.floats()], flush=True)
    w = T.of("Sizes"); a = T.tab("Sizes", w); T.drag(a, at(2500, 300), hold=1.0); w = T.of("Sizes"); assert w, f"no window of its own: {[rect(f) for f in T.floats()]}"; wanted = 100 * TWO / 100
    box = until(lambda: text_size.square(text_size.RED), 30, None); shot("extension out")
    R.add(inside(rect(w), S2) and bool(box) and box[0] >= S2[0] and max(abs(box[2] - wanted), abs(box[3] - wanted)) <= 2, f"the page is on screen 2 with its window {rect(w)}: a square of 100 is {box}, {wanted} wanted")
    if not box: return
    T.hand.click((box[0] + box[2] - 10, box[1] + box[3] - 10)); R.add(bool(until(lambda: text_size.square(text_size.GREEN), 20, None)), "a click in the square's corner is the page's")
    k = TWO / 100; T.hand.click((box[0] + 50 * k, box[1] + 121 * k)); time.sleep(0.5)
    for ch in "ABC": press(ch); time.sleep(0.1)
    blue = until(lambda: text_size.square((0, 0, 255)), 20, None); R.add(bool(blue), f"“abc” typed into the page's field: {blue}"); shot("extension used")
    edges(w, "extension: "); now = text_size.square(text_size.GREEN); r = client(w); R.add(bool(now) and r[0] <= now[0] and now[1] >= r[1] and now[2] == box[2], f"the page went along: {now} in {r}")
    T.drag(T.tab("Sizes", w), at(900, 500), hold=1.2); now = until(lambda: text_size.square(text_size.GREEN), 20, None); shot("extension docked"); R.add(set(T.floats()) <= was and bool(now) and now[0] < S1[2] and abs(now[2] - ONE) <= 2, f"docked again the page is in the main window, as it was: {now}")

@step
def script_panel():
    """a script's panel in a window on the second screen: its button, its field, all four edges"""
    count = lambda n: T.script('var n = 0; for (var i = 1; i <= app.project.numItems; i++) n += app.project.item(i).name == "%s"; "count " + n;' % n)
    T.d.menu("Window", "Walk.jsx"); T.d.settle(); shot("script panel opened"); print("windows:", [(rect(f), dpi(f), [n[0] for n in T.names(f)][:8]) for f in T.floats()], flush=True)
    title = next(n[0] for f in [None, *T.floats()] for n in (T.names(f) if f else T.d.panels.read()) if re.fullmatch(r"Walk(\.jsx)?", n[0]) and n[3] > n[1])
    T.drag(T.tab(title, T.of(title)), at(2500, 300), hold=1.0); w = T.of(title); assert w, f"no window of its own: {[rect(f) for f in T.floats()]}"; R.add(inside(rect(w), S2) and dpi(w) == TWO, f"the script's panel is on screen 2: {rect(w)}, {dpi(w)} %")
    T.hand.click(T.find("^Press it$", w)); R.add(bool(until(lambda: "count 1" in count("pressed"), 20, None)), f"its button runs its script: {count('pressed')[-40:]}")
    n = [n for n in T.names(w) if n[0] == "field"]; b = next(n for n in T.names(w) if n[0] == "Press it"); T.hand.click(((n[0][1] + n[0][3]) / 2, (n[0][2] + n[0][4]) / 2) if n else ((b[1] + b[3]) / 2, b[4] + 18 * TWO / 100)); press("Ctrl+A")
    for ch in "XYZ": press(ch); time.sleep(0.1)
    press("Enter"); T.d.settle(); R.add(bool(until(lambda: "count 1" in count("said xyz"), 20, None)), "what is typed into its field reaches the script"); shot("script panel used")
    wide = lambda: next((n[3] - n[1] for n in T.names(w) if n[0] == "Press it"), 0); before = wide(); edges(w, "script panel: "); shot("script panel sized"); print("its button was", before, "wide, now", wide(), flush=True)
    T.drag(T.tab(title, w), at(900, 500), hold=1.2); R.add(T.of(title) is None, "docked again")

@step
def switched_off():
    """the switch in Preferences off: drawn in the main window as before, with two screens too"""
    home = T.bae.home; quit_bae(); path = os.path.join(home, "config", "preferences.json"); saved = open(path, encoding="utf-8").read(); told = json.loads(saved); told["data"]["appearance.floating_panels_are_windows"] = False; open(path, "w", encoding="utf-8").write(json.dumps(told))
    T.start(home=home); n = len(T.floats()); name = "Align" if any(m[0] == "Align" for m in T.d.panels.read()) else "Audio"; T.drag(T.tab(name), at(900, 420), hold=1.0); shot("switched off"); R.add(n == 0 and not T.floats(), f"switched off, {name} dragged out is in the main window: windows {[rect(f) for f in T.floats()]}")
    quit_bae(); open(path, "w", encoding="utf-8").write(saved); T.start(home=home); scene()

@step
def viewer():
    """the Composition panel on the second screen: as many pictures a second as in the main window"""
    save = os.path.join(OUT, "play.bae"); home = T.bae.home
    print(T.script('var c = app.project.items.addComp("PLAY", 1280, 720, 1, 10, 30); for (var i = 0; i < 6; i++) { var s = c.layers.addSolid([i / 6, 0.5, 1 - i / 6], "S" + i, 300, 300, 1); var p = s.property("Transform").property("Position"); p.setValueAtTime(0, [100 + 180 * i, 100]); p.setValueAtTime(9, [1100 - 150 * i, 620]); s.property("Transform").property("Rotate Z").setValueAtTime(0, 0); s.property("Transform").property("Rotate Z").setValueAtTime(9, 360); } c.openInViewer(); app.project.save(new File(%s)); "saved";' % json.dumps(save.replace("\\", "/")))[-200:], flush=True)
    time.sleep(3)
    def play(label):
        env = {**os.environ, "BAE_HOME": home, "BAE_PLAY_REPORT": "12", "BAE_PLAY_COMP": "PLAY"}; log = os.path.join(OUT, f"play_{label}.txt")
        with open(log, "wb") as f:
            p = subprocess.Popen([EXE, "--log", "info", save], stdout=f, stderr=f, env=env); began = time.time(); shown = False
            while p.poll() is None and time.time() - began < 150:
                time.sleep(1)
                if not shown and time.time() - began > 25: shot("playing " + label); shown = True
            if p.poll() is None: p.kill(); print("play did not end", flush=True)
        text = open(log, encoding="utf-8", errors="replace").read(); found = re.findall(r"play report: .*|pictures in each second.*", text); print(label, found, flush=True); m = re.search(r"play report: ([\d.]+) pictures", text); return m and float(m.group(1))
    quit_bae(); inside_ = [play("main 1"), play("main 2")]; T.start(home=home)
    print(T.bae.tool("script_run", source='app.open(new File(%s)); "open"' % json.dumps(save.replace("\\", "/")))[-120:], flush=True); time.sleep(8)
    name = next((n[0] for n in T.d.panels.read() if n[0].startswith("Composition") and n[4] - n[2] < 60), "Composition"); w = T.undock(name, at(2400, 250)); r = rect(w)
    U.SetWindowPos(W.HWND(w), None, *map(int, at(1960, 40)), 1500, 900, 4); time.sleep(3); shot("viewer out"); R.add(rect(w)[2] - rect(w)[0] == 1500, f"the Composition panel is out: {r} -> {rect(w)}")
    quit_bae(); out_ = [play("float 1"), play("float 2")]
    R.add(all(inside_ + out_) and min(out_) >= 0.9 * min(inside_), f"pictures a second: in the main window {inside_}, floating {out_}"); T.start(home=home); shot("after playing")

def main():
    if not HERE_ONLY: setscales()
    print("screens:", list(displays()), (VX, VY, VW, VH), flush=True)
    try:
        T.start(); scene(); shot("start")
        for f in STEPS:
            if PARTS and f.__name__ not in PARTS: continue
            print("--", f.__name__, flush=True)
            try:
                if T.bae.process.poll() is not None: R.add(False, f"BAE has ended: {T.bae.process.poll()}"); T.start(home=T.bae.home); scene()
                f()
            except Exception as e:  # noqa: BLE001
                shot("stopped in " + f.__name__); R.add(False, f"{f.__name__} stopped: {str(e)[:900]!r}"); traceback.print_exc(limit=3)
                try: press("Esc Esc")
                except Exception: pass
    finally:
        log = open(T.bae.log.name, encoding="utf-8", errors="replace").read()
        print("--- log\n" + "\n".join(l for l in log.splitlines() if re.search("ERROR|WARN|panic", l))[-3000:], flush=True)
        R.end(T.bae)
main()
