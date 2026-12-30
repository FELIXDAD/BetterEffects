"""BAE's real window on this Mac, kept open: runs each steps/run.py. (The pointer's lock is the caller's.)"""
import contextlib, io, json, os, re, shutil, subprocess, sys, time, traceback, urllib.request
import signal
import numpy as np
sys.path.insert(0, os.path.expanduser("~/orca/bae-leader/tools"))
import mac_guard as guard
signal.signal(signal.SIGTERM, lambda *a: sys.exit("ended from outside"))
from PIL import Image
W = "/private/tmp/bae-text-mask"; os.chdir(W)
EXE = sys.argv[1]; HOME = W + "/machome"
KEY = dict(zip("ASDFGHJKLZXCVBNM", [0,1,2,3,5,4,38,40,37,6,7,8,9,11,45,46])); KEY.update(dict(zip("QWERTYUIOP", [12,13,14,15,17,16,32,34,31,35]))); KEY.update(dict(zip("1234567890", [18,19,20,21,23,22,26,28,25,29])))
KEY.update({"`":50,"=":24,"-":27,"Esc":53,"Enter":36,"PadEnter":76,"Delete":117,"Backspace":51,"Space":49,"Tab":48,"Left":123,"Right":124,"Down":125,"Up":126,"Home":115,"End":119})
FLAG = {"Shift": 0x20000, "Ctrl": 0x100000, "Alt": 0x80000, "Control": 0x40000}; MOD = {"Shift": 56, "Ctrl": 55, "Alt": 58, "Control": 59}
class UserMoved(Exception): pass
class Tool:
    def __init__(s): s.p = subprocess.Popen(["./hand"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
    def __call__(s, *w):
        s.p.stdin.write(" ".join(map(str, w)) + "\n"); s.p.stdin.flush(); return s.said(json.loads(s.p.stdout.readline())[0])
    stopped = None
    def said(s, r):
        if isinstance(r, str) and r.startswith("STOP"): s.stopped = r; raise guard.NotOurs(r + ": nothing more is sent")
        return r
    def ours(s, at=None):
        """Before every key and click: the program in front is this BAE, or the walk ends."""
        if s.stopped: raise guard.NotOurs(s.stopped)
        try: guard.check(bae.pid, at=at) if at else guard.check(bae.pid)
        except guard.NotOurs as e: s.stopped = str(e); raise
T = Tool()
NAMES = {"Ctrl": "command", "Alt": "option", "Shift": "shift", "Control": "control"}
@contextlib.contextmanager
def pressing(key, mods=()):
    """Around every key (mac_guard.pressing): not one that others take, ours before it and ours after it; else the walk ends."""
    if T.stopped: raise guard.NotOurs(T.stopped)
    try:
        with guard.pressing(bae.pid, key, [NAMES[m] for m in mods]): yield
    except guard.NotOurs as e: T.stopped = T.stopped or str(e); T("release"); raise
def press(keys):
    chords = keys.split(" ")
    while chords:
        chord = chords.pop(0); *mods, k = chord.split("+") if chord != "+" else ["+"]; n = 1
        while chords and chords[0] == chord: chords.pop(0); n += 1  # (MM, UU: pressed at once, or they are not one press; who has the keys is asked between them.)
        with pressing(k, mods):
            for i in range(n):
                if i and guard.has_keys() != bae.pid: raise guard.NotOurs(f"STOPPED: after {chord} the keys go to {guard.has_keys()}, not ours ({bae.pid})")
                f = 0
                for x in mods: f |= FLAG[x]; T("k", MOD[x], 1, f, 0); time.sleep(.03)
                T("k", KEY[k], 1, f, 0); time.sleep(.04); T("k", KEY[k], 0, f, 0); time.sleep(.03)
                for x in reversed(mods): f &= ~FLAG[x]; T("k", MOD[x], 0, f, 0); time.sleep(.03)
                time.sleep(.08)
class Hand:
    at = None
    def check(s):
        if os.path.exists("steps/stop"): raise UserMoved("the pointer's time is over")
        if s.at:
            x, y = T("at")
            if abs(x - s.at[0]) > 4 or abs(y - s.at[1]) > 4: s.at = None; raise UserMoved(f"the pointer is at {x},{y}")
    def ev(s, t, p, n=0): T("m", t, round(p[0], 1), round(p[1], 1), n); s.at = p
    def go(s, to, steps=8, t=5):
        s.check(); x, y = s.at or T("at")
        for i in range(1, steps + 1): s.ev(t, (x + (to[0] - x) * i / steps, y + (to[1] - y) * i / steps), 1 if t == 6 else 0); time.sleep(.012)
        time.sleep(.08)
    def held(s, keys, down):
        f = 0
        for k in keys: f |= FLAG[k]
        for k in keys:
            if not down: T("k", MOD[k], 0, 0, 0); continue
            with pressing(NAMES[k]): T("k", MOD[k], 1, f, 0)
        T("flags", f if down else 0); time.sleep(.08)
    def click(s, at, button="left", times=1, keys=()):
        T.ours(at); s.go(at); T.ours(at); s.held(keys, True); d, u = (1, 2) if button == "left" else (3, 4)
        for n in range(times): s.ev(d, at, n + 1); time.sleep(.04); s.ev(u, at, n + 1); time.sleep(.05)
        s.held(keys, False); time.sleep(.2)
    def drag(s, a, b, keys=(), hold=.15, button="left"):
        T.ours(a); s.go(a); T.ours(a); s.held(keys, True); s.ev(1, a, 1); time.sleep(.08); far = max(abs(b[0]-a[0]), abs(b[1]-a[1]), 1)
        s.go((a[0] + (b[0]-a[0]) / far * min(5, far), a[1] + (b[1]-a[1]) / far * min(5, far)), 3, 6); s.go(b, 14, 6); time.sleep(hold); s.ev(2, b, 1); s.held(keys, False); time.sleep(.2)
class Panels:
    def read(s): return [tuple(x[:5]) for x in T("ax", bae.pid)]
class Bae:
    def __init__(s):
        shutil.rmtree(HOME, ignore_errors=True); os.makedirs(HOME + "/config"); json.dump({"kind": "bae-preferences", "version": 1, "data": {"startup_repair.enable_home_screen": False}}, open(HOME + "/config/preferences.json", "w"))
        s.log = open(W + "/bae.log", "wb"); s.process = subprocess.Popen([EXE, "--safe-mode", "--log", "info", *([os.environ["PROJECT"]] if os.environ.get("PROJECT") else [])], stdout=s.log, stderr=s.log, env={**os.environ, "BAE_HOME": HOME, "BAE_LANG": "en", "BAE_CLIPBOARD": "org.bae.textmask"}); s.pid = s.process.pid; s.session = None; s.n = 0
    def endpoint(s):
        for f, _, files in os.walk(HOME):
            if "mcp-endpoint.json" in files:
                t = json.load(open(f + "/mcp-endpoint.json"))
                if t["pid"] == s.pid: return t
    def ask(s, method, params):
        end = time.time() + 60
        while not (at := s.endpoint()) and time.time() < end: time.sleep(.2)
        s.n += 1; body = {"jsonrpc": "2.0", "method": method, "params": params}
        if not method.startswith("notifications/"): body["id"] = s.n
        h = {"Authorization": "Bearer " + at["token"], "Content-Type": "application/json", "Accept": "application/json, text/event-stream"}
        if s.session: h["Mcp-Session-Id"] = s.session
        with urllib.request.urlopen(urllib.request.Request(at["url"], json.dumps(body).encode(), h), timeout=60) as a: s.session = a.headers.get("Mcp-Session-Id") or s.session; data = a.read()
        return json.loads(data) if data.strip() else None
    def tool(s, name, **a):
        if not s.session: s.ask("initialize", {"protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": {"name": "walk", "version": "1"}}); s.ask("notifications/initialized", {})
        got = s.ask("tools/call", {"name": name, "arguments": a}); r = got.get("result", got); return "".join(c.get("text", "") for c in r.get("content", [])) or json.dumps(got)
    def window(s): ws = [w for w in T("win", s.pid) if w[5] == 0 and w[3] > 500]; return max(ws, key=lambda w: w[3] * w[4]) if ws else None
    def front(s):
        for _ in range(12):
            T("front", s.pid); time.sleep(.25)
            if T("would") == "yes": return True
        return False
def grab(box=None):
    w = bae.window(); f = W + "/grab.png"; subprocess.run(["screencapture", "-x", "-o", "-l", str(w[0]), f]); im = Image.open(f).convert("RGB")
    if box: im = im.crop((int(box[0] - w[1]), int(box[1] - w[2]), int(box[2] - w[1]), int(box[3] - w[2])))
    return im
def shot(name, box=None, half=True):
    im = grab(box); im = im.resize((im.width * 2 // 3, im.height * 2 // 3)) if half and im.width > 1300 else im; im.save(f"shots/{len(os.listdir('shots')):02}_{name}.png")
class Desk:
    COMP = (640, 360); view = None
    def __init__(s): s.panels, s.hand = Panels(), Hand()
    def script(s, src): return bae.tool("script_run", source=src)
    def rects(s, pat, inside=None): return [n[1:5] for n in s.panels.read() if re.search(pat, n[0]) and n[3] > n[1] and (not inside or (inside[0] <= n[1] and inside[1] <= n[2] and n[3] <= inside[2] + 5 and n[4] <= inside[3] + 5))]
    def rect(s, pat, inside=None, which=0):
        end = time.time() + 5
        while True:
            f = s.rects(pat, inside)[which:]
            if f: return f[0]
            assert time.time() < end, f"nothing is named {pat}"; time.sleep(.3)
    def middle(s, *a, **k): l, t, r, b = s.rect(*a, **k); return (l + r) / 2, (t + b) / 2
    def look(s):
        v = s.rect("^Composition$"); a = np.asarray(grab(v)).astype(int); black = (a.max(2) == 0); xs = np.where(black.sum(0) > 40)[0]; ys = np.where(black.sum(1) > 40)[0]
        x0, x1, y0, y1 = xs[0], xs[-1] + 1, ys[0], ys[-1] + 1; k = (x1 - x0) / s.COMP[0]; s.view = v[0] + x0, v[1] + y0, k; print("the comp:", [round(q, 2) for q in s.view], "ratio", round((y1 - y0) / s.COMP[1] / k, 3)); s.box = v
    def comp(s, x, y):
        if not s.view: s.look()
        return s.view[0] + x * s.view[2], s.view[1] + y * s.view[2]
    def menu(s, *path): r = T("menu", bae.pid, "|" + "|".join(path)); time.sleep(.6); print("   menu", " > ".join(path), r if r != "pressed" else ""); return r
G = globals(); G.update(__name__="walk")
class Tee(io.StringIO):
    def write(s, x): sys.__stdout__.write(x); sys.__stdout__.flush(); return super().write(x)
bae = None
try:
    with guard.ours():
        bae = Bae(); d = Desk(); T("ours", bae.pid); print("pid", bae.pid, flush=True); end = time.time() + 3 * 3600
        while time.time() < end and bae.process.poll() is None and not T.stopped:
            if not os.path.exists("steps/run.py"): time.sleep(.15); continue
            src = open("steps/run.py", encoding="utf-8").read(); os.remove("steps/run.py")
            if src.startswith("# STOP"): break
            shutil.rmtree("shots", ignore_errors=True); os.makedirs("shots"); os.path.exists("steps/stop") and os.remove("steps/stop"); o = Tee(); t = time.time(); d.hand.at = None; was = T("source", "com.apple.keylayout.ABC")
            with contextlib.redirect_stdout(o):
                try: exec(compile(src, "step.py", "exec"), G)
                except BaseException: print(traceback.format_exc()[-1500:])
                print("STEP %.0f s" % (time.time() - t), "| " + T.stopped if T.stopped else "")
            T("release"); T("flags", 0); T("source", was); open("steps/said.tmp", "w", encoding="utf-8").write(o.getvalue()); os.replace("steps/said.tmp", "steps/said.txt")
        print("ended", bae.process.poll(), T.stopped or "")
finally:
    try: T("release")
    except BaseException: pass
    if bae: bae.process.kill()
    open("steps/ended", "w").write(T.stopped or "ended")
