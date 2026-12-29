"""speed.py <out folder> <name>=<bae.exe> <name>=<bae.exe>...: the programs in turn, on this computer.

Start (process to window), opening a large project, one frame of evaluating and encoding, one
frame of the whole interface while a value is dragged. The first program is what the others
are compared with. Medians; the rounds go round the programs, so that a slow minute hits all."""
import atexit, ctypes, json, os, pathlib, shutil, signal, statistics, subprocess, sys, tempfile, time

LONGEST = float(os.environ.get("LONGEST", "900"))  # seconds
BEGAN = time.perf_counter()
# Every settings folder BAE gets is in this one, which goes when the script ends, however it ends.
HOMES = tempfile.mkdtemp(prefix="bae-homes-")
atexit.register(shutil.rmtree, HOMES, ignore_errors=True)
for sign in (signal.SIGTERM, signal.SIGINT): signal.signal(sign, lambda *_: sys.exit(1))
def new_home():
    """The settings folder for the next program; the one before is not needed any more."""
    for old in os.scandir(HOMES): shutil.rmtree(old.path, ignore_errors=True)
    return tempfile.mkdtemp(dir=HOMES)
ROUNDS = int(os.environ.get("ROUNDS", "5"))
FRAMES, STEPS = 16, 100
PARTS = os.environ.get("PARTS", "start,open,edit,frame,drag").split(",")
out = pathlib.Path(sys.argv[1]).resolve(); out.mkdir(parents=True, exist_ok=True)
programs = [(a.split("=", 1)[0], pathlib.Path(a.split("=", 1)[1]).resolve(strict=True)) for a in sys.argv[2:]]
WIN = os.name == "nt"

SCENE = """
(function () {
  var seed = 77 + %(n)d; function r() { seed = (seed * 16807) %% 2147483647; return seed / 2147483647; }
  var comp = app.project.items.addComp("C%(n)d", 1280, 720, 1, 10, 30);
  for (var i = 0; i < %(layers)d; i++) {
    var l = i %% 5 == 4 ? comp.layers.addText("Text " + i) : comp.layers.addSolid([r(), r(), r()], "S" + i, 40, 40, 1, 10);
    var t = l.property("ADBE Transform Group");
    var p = t.property("ADBE Position"), o = t.property("ADBE Opacity"), z = t.property("ADBE Rotate Z");
    for (var k = 0; k < 6; k++) { p.setValueAtTime(k * 1.5, [r() * 1280, r() * 720]); o.setValueAtTime(k * 1.5, 30 + r() * 70); }
    if (i %% 4 == 0) z.expression = "time * 40 + index"; else { z.setValueAtTime(0, 0); z.setValueAtTime(9, r() * 720); }
    if (i %% 6 == 0) l.property("ADBE Effect Parade").addProperty("ADBE Gaussian Blur 2").property(1).setValue(4);
  }
  return comp.numLayers;
}())
"""

try:
    if not WIN: raise OSError("not Windows")
    from ctypes import wintypes as W
    K = ctypes.WinDLL("kernel32", use_last_error=True)
    K.CreateToolhelp32Snapshot.restype = K.OpenThread.restype = W.HANDLE
    K.OpenThread.argtypes = (W.DWORD, W.BOOL, W.DWORD); K.CloseHandle.argtypes = (W.HANDLE,)
    K.QueryThreadCycleTime.argtypes = K.QueryProcessCycleTime.argtypes = (W.HANDLE, ctypes.POINTER(ctypes.c_ulonglong))
    K.GetThreadTimes.argtypes = (W.HANDLE,) + (ctypes.POINTER(W.FILETIME),) * 4
    class ENTRY(ctypes.Structure):
        _fields_ = [(n, W.DWORD) for n in ("size", "usage", "thread", "owner")] + [("base", W.LONG), ("delta", W.LONG), ("flags", W.DWORD)]
    K.Thread32First.argtypes = K.Thread32Next.argtypes = (W.HANDLE, ctypes.POINTER(ENTRY))
    CYCLES = True
except Exception as e:
    print("no cycles on this computer:", repr(e)); CYCLES = False

def first_thread(pid):
    """A handle of the thread the program began with: it draws the interface."""
    shot = K.CreateToolhelp32Snapshot(4, 0); e = ENTRY(); e.size = ctypes.sizeof(e); best = None
    there = K.Thread32First(shot, ctypes.byref(e))
    while there:
        if e.owner == pid and (h := K.OpenThread(0x0800, False, e.thread)):
            t = [W.FILETIME() for _ in range(4)]; K.GetThreadTimes(h, *map(ctypes.byref, t))
            born = (t[0].dwHighDateTime << 32) | t[0].dwLowDateTime
            if best is None or born < best[0]:
                if best: K.CloseHandle(best[1])
                best = (born, h)
            else: K.CloseHandle(h)
        there = K.Thread32Next(shot, ctypes.byref(e))
    K.CloseHandle(shot)
    return best and best[1]

def cycles(ask, handle):
    n = ctypes.c_ulonglong(); ask(handle, ctypes.byref(n)); return n.value / 1e6

def work(exe, *args, data=None, env=None, safe=True):
    """Milliseconds, and the million cycles of the first thread and of the whole program."""
    home = new_home()
    with tempfile.TemporaryFile() as source, tempfile.TemporaryFile() as sink, tempfile.TemporaryFile() as log:
        source.write(data or b""); source.seek(0); began = time.perf_counter()
        p = subprocess.Popen([exe, *(["--safe-mode"] if safe else []), *map(str, args)], stdin=source, stdout=sink, stderr=log,
                             env=dict(os.environ, BAE_HOME=home, BAE_LANG="en", **(env or {})))
        try: main = first_thread(p.pid) if CYCLES else None
        except Exception as e: print("no first thread:", repr(e)); main = None
        code = p.wait(600); ms = (time.perf_counter() - began) * 1000
        if code: log.seek(0); raise SystemExit(f"{args[:2]}: {code} {log.read()[-1500:]}")
        if not CYCLES: return ms, 0.0, 0.0
        try: got = cycles(K.QueryThreadCycleTime, main) if main else 0.0, cycles(K.QueryProcessCycleTime, int(p._handle))
        except Exception as e: print("no cycles:", repr(e)); got = 0.0, 0.0
        if main: K.CloseHandle(main)
        return ms, *got

def run(exe, *args, data=None, env=None, ok=True, safe=True):
    home = new_home()
    began = time.perf_counter()
    p = subprocess.run([exe, *(["--safe-mode"] if safe else []), *map(str, args)], input=data, capture_output=True, timeout=600,
                       env=dict(os.environ, BAE_HOME=home, BAE_LANG="en", **(env or {})))
    ms = (time.perf_counter() - began) * 1000
    if ok and p.returncode:
        raise SystemExit(f"{exe.name} {args[:2]}: {p.returncode}\n{p.stderr[-2000:].decode(errors='replace')}")
    return ms, p.stdout

def call(tool, args, n):
    return {"jsonrpc": "2.0", "id": n, "method": "tools/call", "params": {"name": tool, "arguments": args}}

FIRST = [{"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {"protocolVersion": "2025-11-25",
              "capabilities": {}, "clientInfo": {"name": "speed", "version": "1"}}},
             {"jsonrpc": "2.0", "method": "notifications/initialized"}]

def talk(exe, project, calls, *more):
    text = "".join(json.dumps(m) + "\n" for m in FIRST + calls)
    where = [project] if project.exists() else ["--create", project]
    ms, said = run(exe, "mcp", "--permission", "any-layer", *more, *where, data=text.encode())
    return ms, [json.loads(l) for l in said.splitlines() if l.strip()]

def scene(exe):
    project = out / "big.bae"
    if not project.exists():
        for n in range(4):
            code = SCENE % dict(n=n, layers=250)
            _, said = talk(exe, project, [call("script_run", {"source": code}, 1)])
            answer = json.loads(said[-1]["result"]["content"][0]["text"])
            if answer["output"].get("error") or answer["output"]["result"] != 250: raise SystemExit(str(answer)[:900])
    return project

PLUG = """
(function () {
  var comp = app.project.items.addComp("P", 320, 180, 1, 4, 30), ids = ["com.example.vignette/vignette", "com.example.posterize/posterize", "com.example.box-blur/box-blur"], n = 0;
  for (var i = 0; i < 90; i++) {
    var l = comp.layers.addSolid([i / 90, 0.5, 0.3], "S" + i, 60, 60, 1, 4), p = l.property("ADBE Transform Group").property("ADBE Position");
    p.setValueAtTime(0, [i * 3, 20 + i]); p.setValueAtTime(3, [300 - i * 3, 160 - i]);
    var e = l.property("ADBE Effect Parade").addProperty(ids[i % 3]); if (!e) continue; n++;
    var v = e.property(1); if (v && v.canVaryOverTime && typeof v.value === "number") { v.setValueAtTime(0, v.value); v.setValueAtTime(3, v.value + 1); }
  }
  return n;
}())
"""

# (After Effects' own plug-ins on this computer have no part in it.)
os.environ["BAE_AEX_ONLY_PLUGIN_PATH"] = str(out / "no-plug-ins"); (out / "no-plug-ins").mkdir(exist_ok=True)

def plugged(exe):
    """A comp whose layers have plug-in effects with values that change."""
    project = out / "plug.bae"
    if not project.exists():
        os.environ["BAE_PLUGIN_PATH"] = os.environ["PLUGINS"]
        text = "".join(json.dumps(m) + "\n" for m in FIRST + [call("script_run", {"source": PLUG}, 1)])
        p = subprocess.run([exe, "mcp", "--permission", "any-layer", "--create", str(project)], input=text.encode(), capture_output=True, timeout=300, env=dict(os.environ, BAE_HOME=new_home()))
        said = json.loads(json.loads(p.stdout.splitlines()[-1])["result"]["content"][0]["text"])
        print("plug-in layers", said["output"].get("result"), said["output"].get("error"))
        if said["output"].get("result") != 90: raise SystemExit("no plug-in effects")
    return project

AE_PLUG = """
(function () {
  var comp = app.project.items.addComp("A", 320, 180, 1, 4, 30), n = 0;
  for (var i = 0; i < 12; i++) {
    var inner = app.project.items.addComp("I" + i, 90, 60, 1, 4, 30), s = inner.layers.addSolid([i / 12, 0.5, 0.3], "S", 30, 30, 1, 4), p = s.property("ADBE Transform Group").property("ADBE Position");
    p.setValueAtTime(0, [5, 10 + i]); p.setValueAtTime(4, [80, 50 - i]);
    var l = comp.layers.add(inner); l.property("ADBE Transform Group").property("ADBE Position").setValue([30 + (i % 4) * 80, 30 + Math.floor(i / 4) * 60]);
    if (l.property("ADBE Effect Parade").addProperty("BAE Speed")) n++;
  }
  return n;
}())
"""

def ae_env():
    """What finds the stand-in AE plug-in, made once with rustc (tools/windows/test_plug_in.rs), and nothing else."""
    where = out / "ae-plug-ins"
    if not (where / "speed.aex").exists():
        where.mkdir(exist_ok=True)
        subprocess.run(["rustc", "--edition", "2024", "--crate-type", "cdylib", "-C", "panic=abort", "-o", str(where / "speed.aex"), os.environ["AE_PLUG_SOURCE"]],
                       cwd=where, check=True, env=dict(os.environ, PLUG_IN_NAME="BAE Speed", PLUG_IN_COLOR="230,40,200"))
    return {"BAE_AEX_PLUGIN_PATH": str(where), "BAE_AEX_ONLY_PLUGIN_PATH": "1"}

def ae_plugged(exe):
    """A comp with twelve layers an AE plug-in draws anew in every frame."""
    project = out / "ae.bae"
    if not project.exists():
        text = "".join(json.dumps(m) + "\n" for m in FIRST + [call("script_run", {"source": AE_PLUG}, 1)])
        p = subprocess.run([exe, "mcp", "--permission", "any-layer", "--create", str(project)], input=text.encode(), capture_output=True, timeout=300, env=dict(os.environ, BAE_HOME=new_home(), **ae_env()))
        said = json.loads(json.loads(p.stdout.splitlines()[-1])["result"]["content"][0]["text"])
        print("AE plug-in layers", said["output"].get("result"), said["output"].get("error"))
        if said["output"].get("result") != 12: project.unlink(missing_ok=True); raise RuntimeError("no AE effects")
    return project

def window(exe):
    """Milliseconds from the process to its window."""
    from ctypes import wintypes as W
    user = ctypes.WinDLL("user32", use_last_error=True)
    user.GetWindowThreadProcessId.argtypes = (W.HWND, ctypes.POINTER(W.DWORD))
    user.GetWindowRect.argtypes = (W.HWND, ctypes.POINTER(W.RECT)); user.IsWindowVisible.argtypes = (W.HWND,)
    user.PostMessageW.argtypes = (W.HWND, W.UINT, W.WPARAM, W.LPARAM)
    home = new_home(); began = time.perf_counter()
    proc = subprocess.Popen([exe, "--safe-mode"], env=dict(os.environ, BAE_HOME=home), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    found = []
    @ctypes.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
    def look(handle, _):
        pid = W.DWORD(); user.GetWindowThreadProcessId(handle, ctypes.byref(pid))
        if pid.value == proc.pid and user.IsWindowVisible(handle):
            rect = W.RECT(); user.GetWindowRect(handle, ctypes.byref(rect))
            if rect.right - rect.left > 500: found.append(handle); return False
        return True
    try:
        while not found:
            if proc.poll() is not None or time.perf_counter() - began > 120: raise SystemExit("no window")
            user.EnumWindows(look, 0)
            if not found: time.sleep(.002)
        ms = (time.perf_counter() - began) * 1000
        return ms
    finally:
        if proc.poll() is None: proc.kill(); proc.wait()

AE_FAILED = []

def whole(said):
    return float(said.decode().split(" in ")[1].split(" ms")[0])

def main():
    exe0 = programs[0][1]; project = scene(exe0)
    print("project", sum(f.stat().st_size for f in project.rglob("*") if f.is_file()) if project.is_dir() else project.stat().st_size, "bytes")
    got = {}
    if "tools" in PARTS:
        # What agents read, to the letter.
        lists = {n: json.dumps(talk(e, out / f"tools{n}.bae", [{"jsonrpc": "2.0", "id": 1, "method": "tools/list"}])[1][-1]) for n, e in programs}
        first = lists[programs[0][0]]
        print("tools/list", {n: ("the same" if l == first else "NOT THE SAME", len(l), json.loads(l)["result"].get("nextCursor")) for n, l in lists.items()})
    def note(what, name, v):
        got.setdefault(what, {}).setdefault(name, []).append(v)
        print(f"{time.perf_counter() - BEGAN:6.0f} s  {what:44} {name:8} {v:10.3f}", flush=True)
    sheet = {"BAE_SMOKE_PANELS": "timeline@680x300", "BAE_SMOKE_INVOKE": "none", "BAE_SMOKE_SIZE": "700x320"}
    for i in range(-1, ROUNDS):
        if time.perf_counter() - BEGAN > LONGEST: print("stopped here: long enough"); break
        # (Each is at each place as often as the others.)
        k = (i + 1) % len(programs); turn = programs[k:] + programs[:k]
        for name, exe in (turn if (i + 1) // len(programs) % 2 else turn[::-1]):
            def three(what, got3):
                note(what + ", ms", name, got3[0])
                if WIN: note(what + ", first thread Mc", name, got3[1]); note(what + ", all Mc", name, got3[2])
            if "start" in PARTS:
                three("--version", work(exe, "--version"))
                three("start, 9 frames of interface", work(exe, "--headless", "--smoke-test", "9", env=sheet))
                if WIN: note("start to window, ms", name, window(exe))
            if "open" in PARTS:
                three("open, write as JSON", work(exe, "export-json", project, "-o", out / "x.json"))
                nothing = work(exe, "--headless")
                three("open", [x - y for x, y in zip(work(exe, "--headless", project), nothing)])
            if "edit" in PARTS:
                calls = [call("comp_create", {"name": f"N{k}", "width": 100, "height": 100}, k + 1) for k in range(200)]
                text = "".join(json.dumps(m) + "\n" for m in FIRST + calls).encode()
                three("open, 200 commands", work(exe, "mcp", "--permission", "any-layer", "--no-autosave", project, data=text))
            if "save" in PARTS:
                # The project is saved after each command: once as a new file, then at its end.
                copy = out / f"save-{name}.bae"; shutil.copy(project, copy)
                calls = [call("comp_create", {"name": f"N{k}", "width": 100, "height": 100}, k + 1) for k in range(40)]
                text = "".join(json.dumps(m) + "\n" for m in FIRST + calls).encode()
                three("open, 40 commands, each saved", work(exe, "mcp", "--permission", "any-layer", copy, data=text))
                note("the file after that, bytes", name, copy.stat().st_size); copy.unlink()
            if "plug" in PARTS:
                where = plugged(exe0)
                said = run(exe, "render", where, "--comp", "P", "--frames", "0-89", "-o", out / "p_####.png", "--json", safe=False)[1]
                each = [f["render_ms"] for f in json.loads(said)["frames"][10:]]
                note("90 plug-in effects: encode a frame, ms", name, statistics.median(each))
                note("90 plug-in effects: fastest fifth, ms", name, statistics.mean(sorted(each)[:16]))
            if "aeplug" in PARTS and not AE_FAILED:
                try:
                    where = ae_plugged(exe0)
                    said = run(exe, "render", where, "--comp", "A", "--frames", "0-59", "-o", out / "a_####.png", "--json", env=ae_env(), safe=False)[1]
                    each = [f["render_ms"] for f in json.loads(said)["frames"][10:]]
                    note("12 AE plug-in effects: a frame, ms", name, statistics.median(each))
                    note("12 AE plug-in effects: fastest fifth, ms", name, statistics.mean(sorted(each)[:10]))
                except (Exception, SystemExit) as e: AE_FAILED.append(1); print("AE plug-in part failed:", str(e)[:400], flush=True)
            if "frame" in PARTS:
                said = run(exe, "render", project, "--comp", "C0", "--frames", f"0-{FRAMES - 1}", "--resolution", "quarter", "-o", out / "f_####.png", "--json")[1]
                r = json.loads(said)
                note("render: first frame ms", name, r["frames"][0]["render_ms"] + r["frames"][0]["eval_ms"])
                note("render: evaluate ms/frame", name, r["stages"]["eval_ms"] / FRAMES)
                note("render: encode ms/frame", name, statistics.median(f["render_ms"] for f in r["frames"][2:]))
            if "drag" in PARTS:
                still = work(exe, "--headless", project, "--smoke-test", "9", env=sheet)
                for what, y in [("drag a layer", 60), ("drag the time", 20)]:
                    steps = [f"600,{y},down"] + [f"{603 + (k if k < STEPS / 2 else STEPS - k)},{y}" for k in range(STEPS + 8)]
                    shot = {"BAE_SMOKE_SCREENSHOT": str(out / f"{what} {name}.bmp")} if i == -1 else {}
                    all3 = work(exe, "--headless", project, "--smoke-test", str(9 + STEPS), env={**sheet, **shot, "BAE_SMOKE_POINTER": "|".join(steps)})
                    three(what + " a frame", [(x - y) / STEPS for x, y in zip(all3, still)])
        if i < 0: got.clear()  # (What Windows reads for the first time.)
        print("round", i, flush=True)
    print(f"\n{'':44}" + "".join(f"{n:>22}" for n, _ in programs))
    for what, by in got.items():
        if any(n not in by for n, _ in programs): continue
        base = statistics.median(by[programs[0][0]]); row = ""
        for n, _ in programs:
            m = statistics.median(by[n]); row += f"{m:12.3f} {((m / base - 1) * 100 if base else 0):+7.1f}%"[:22].rjust(22)
        print(f"{what:44}{row}")
    print("\nagainst the first, round by round: smallest, median, largest")
    for what, by in got.items():
        for n, _ in programs[1:]:
            d = sorted((b / a - 1) * 100 for a, b in zip(by[programs[0][0]], by.get(n, [])) if a)
            if d: print(f"{what:44}{n:>8}{d[0]:+8.1f}{statistics.median(d):+8.1f}{d[-1]:+8.1f} %  ({len(d)})")
    (out / "speed.json").write_text(json.dumps(got, indent=1))

main()
