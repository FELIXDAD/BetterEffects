"""speed.py <out folder> <name>=<bae.exe> <name>=<bae.exe>...: the programs in turn, on this computer.

Start (process to window), opening a large project, one frame of evaluating and encoding, one
frame of the whole interface while a value is dragged. The first program is what the others
are compared with. Medians; the rounds go round the programs, so that a slow minute hits all."""
import ctypes, json, os, pathlib, statistics, subprocess, sys, tempfile, time

LONGEST = float(os.environ.get("LONGEST", "900"))  # seconds
BEGAN = time.perf_counter()
ROUNDS = int(os.environ.get("ROUNDS", "5"))
FRAMES, STEPS = 16, 90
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

def run(exe, *args, data=None, env=None, ok=True):
    home = tempfile.mkdtemp(prefix="bae-home-")
    began = time.perf_counter()
    p = subprocess.run([exe, "--safe-mode", *map(str, args)], input=data, capture_output=True, timeout=600,
                       env=dict(os.environ, BAE_HOME=home, BAE_LANG="en", **(env or {})))
    ms = (time.perf_counter() - began) * 1000
    if ok and p.returncode:
        raise SystemExit(f"{exe.name} {args[:2]}: {p.returncode}\n{p.stderr[-2000:].decode(errors='replace')}")
    return ms, p.stdout

def call(tool, args, n):
    return {"jsonrpc": "2.0", "id": n, "method": "tools/call", "params": {"name": tool, "arguments": args}}

def talk(exe, project, calls, *more):
    first = [{"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {"protocolVersion": "2025-11-25",
              "capabilities": {}, "clientInfo": {"name": "speed", "version": "1"}}},
             {"jsonrpc": "2.0", "method": "notifications/initialized"}]
    text = "".join(json.dumps(m) + "\n" for m in first + calls)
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

def window(exe):
    """Milliseconds from the process to its window."""
    from ctypes import wintypes as W
    user = ctypes.WinDLL("user32", use_last_error=True)
    user.GetWindowThreadProcessId.argtypes = (W.HWND, ctypes.POINTER(W.DWORD))
    user.GetWindowRect.argtypes = (W.HWND, ctypes.POINTER(W.RECT)); user.IsWindowVisible.argtypes = (W.HWND,)
    user.PostMessageW.argtypes = (W.HWND, W.UINT, W.WPARAM, W.LPARAM)
    home = tempfile.mkdtemp(prefix="bae-home-"); began = time.perf_counter()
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
        print(f"{time.perf_counter() - BEGAN:6.0f} s  {what:28} {name:8} {v:10.3f}", flush=True)
    sheet = {"BAE_SMOKE_PANELS": "timeline@1240x680", "BAE_SMOKE_INVOKE": "none"}
    for i in range(-1, ROUNDS):
        if time.perf_counter() - BEGAN > LONGEST: print("stopped here: long enough"); break
        for name, exe in programs:
            if "start" in PARTS:
                note("version ms", name, run(exe, "--version")[0])
                if WIN: note("start to window ms", name, window(exe))
            if "open" in PARTS:
                note("open: export-json ms", name, run(exe, "export-json", project, "-o", out / "x.json")[0])
            if "edit" in PARTS:
                calls = [call("comp_create", {"name": f"N{k}", "width": 100, "height": 100}, k + 1) for k in range(200)]
                note("open and 200 commands ms", name, talk(exe, project, calls, "--no-autosave")[0])
            if "frame" in PARTS:
                said = run(exe, "render", project, "--comp", "C0", "--frames", f"0-{FRAMES - 1}", "--resolution", "quarter", "-o", out / "f_####.png", "--json")[1]
                r = json.loads(said)
                note("render: first frame ms", name, r["frames"][0]["render_ms"] + r["frames"][0]["eval_ms"])
                note("render: evaluate ms/frame", name, r["stages"]["eval_ms"] / FRAMES)
                note("render: encode ms/frame", name, statistics.median(f["render_ms"] for f in r["frames"][2:]))
            if "drag" in PARTS:
                still = whole(run(exe, "--headless", project, "--smoke-test", "9", env=sheet)[1])
                for what, y in [("drag a layer", 60), ("drag the time", 20)]:
                    steps = [f"700,{y},down"] + [f"{703 + (k if k < 150 else 300 - k)},{y}" for k in range(300)]
                    shot = {"BAE_SMOKE_SCREENSHOT": str(out / f"{what} {name}.bmp")} if i == -1 else {}
                    said = run(exe, "--headless", project, "--smoke-test", str(9 + STEPS), env={**sheet, **shot, "BAE_SMOKE_POINTER": "|".join(steps)})[1]
                    note(f"{what} ms/frame", name, (whole(said) - still) / STEPS)
        if i < 0: got.clear()  # (What Windows reads for the first time.)
        print("round", i, flush=True)
    print(f"\n{'':28}" + "".join(f"{n:>22}" for n, _ in programs))
    for what, by in got.items():
        if any(n not in by for n, _ in programs): continue
        base = statistics.median(by[programs[0][0]]); row = ""
        for n, _ in programs:
            m = statistics.median(by[n]); row += f"{m:12.3f} {(m / base - 1) * 100:+7.1f}%"[:22].rjust(22)
        print(f"{what:28}{row}")
    (out / "speed.json").write_text(json.dumps(got, indent=1))

main()
