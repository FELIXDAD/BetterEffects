"""Adapted from the BAE team's speed.py scene and tools/windows/behind_others.py."""
import atexit, hashlib, json, os, pathlib, re, shutil, statistics, subprocess, sys, tempfile, time
from datetime import datetime
sys.path.insert(0, str(pathlib.Path.cwd() / 'tools' / 'windows'))
from behind_others import COMP, Look, RED, near
from bae_window import Bae, press, until

root = pathlib.Path(os.environ["RUNNER_TEMP"])
out = root / "probe"
out.mkdir(exist_ok=True)
os.environ.update(BAE_LANG="en", NO_COLOR="1", HOME=str(out))
HOMES = tempfile.mkdtemp(prefix="bae-homes-")
atexit.register(shutil.rmtree, HOMES, ignore_errors=True)
def new_home():
    """The settings folder for the next program; the one before is not needed any more."""
    for old in os.scandir(HOMES): shutil.rmtree(old.path, ignore_errors=True)
    return tempfile.mkdtemp(dir=HOMES)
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


# Record the Popen call itself, excluding temporary settings and directory setup.
launches = []
def record_launch(event, args):
    if event == "subprocess.Popen":
        launches.append(time.time_ns() / 1e9)

sys.addaudithook(record_launch)


def preview(exe, name, turn):
    dest = out / (name + str(turn))
    dest.mkdir()
    settings = {"startup_repair.enable_home_screen": False, "previews.cache_frames_when_idle": False}
    index = len(launches)
    bae = Bae(str(exe), str(dest), settings, "info,bae_frame=debug,bae_ui_motion::viewer=debug")
    try:
        started = launches[index]
        assert until(bae.endpoint, 60, "endpoint")
        bae.front()
        made = bae.tool("script_run", source=COMP)
        assert "/comps/Behind" in made, made[:300]
        bae.prepared(120)
        look = Look(bae)
        assert until(lambda: "shows " in look.said(), 25, "first picture")
        time.sleep(1)
        bae.front()
        size = os.path.getsize(bae.log.name)
        began = time.perf_counter()
        press(0x20)
        time.sleep(max(0, 10 - (time.perf_counter() - began)))
        elapsed = time.perf_counter() - began
        during = look.said(size)
        # Later screenshot work can append extra frames to bae.txt.
        (dest / "playback.txt").write_text(during, encoding="utf-8")
        if turn == 1:
            bae.shot("play")
            assert near(look.color(), RED), "expected the red test layer"
        shown = re.findall(r"(?m)^(\S+?)Z\s+.*?shows ([\d.]+) s \(asked ([\d.]+) s", during)
        costs = [(float(ms), float(wait)) for ms, wait in re.findall(
            r"bae_frame: ms=([\d.]+) waited=([\d.]+)", during)]
        first = re.search(r"(?m)^(\S+?)Z\s+.*?bae_frame: ms=", look.said())
        assert first, "first frame missing"
        stamp = lambda raw: datetime.fromisoformat(raw + "+00:00").timestamp()
        start_ms = (stamp(first[1]) - started) * 1000
        assert start_ms > 0
        advances = [(stamp(t), round(30 * float(actual))) for t, actual, _ in shown]
        assert len(set(idx for _, idx in advances)) > 2 and costs, "playback did not advance"
        gaps = [1000 * (b[0] - a[0]) for a, b in zip(advances, advances[1:]) if b[1] != a[1]]
        skipped = sum(max(0, b[1] - a[1] - 1) for a, b in zip(advances, advances[1:]))
        return dict(start_ms=start_ms, play_ms=statistics.median(v for v, _ in costs),
                    work_ms=statistics.median(v - wait for v, wait in costs),
                    worst_ms=max(v for v, _ in costs), shown_fps=len(set(idx for _, idx in advances))/elapsed,
                    elapsed_s=elapsed, launched_at=started,
                    display_ms=statistics.mean(gaps), skipped=skipped,
                    mismatch=sum(actual != asked for _, actual, asked in shown))
    finally:
        bae.process.kill()
        bae.process.wait(timeout=30)
        bae.log.close()
        shutil.rmtree(bae.home, ignore_errors=True)

names = sys.argv[1:]
programs = {n: root / "programs" / n / "bae.exe" for n in names}
project = scene(programs[names[0]])
results = {n: [] for n in names}
errors = []
orders = [names, names[::-1], ["host", "ae", "base", "params", "sync"]]
assert all(sorted(order) == sorted(names) for order in orders)
for i, order in enumerate(orders):
    for name in order:
        exe = programs[name]
        entry = {}
        results[name].append(entry)
        entry["open_ms"] = run(exe, "--headless", project)[0]
        destination = out / (name + str(i) + "-frames")
        destination.mkdir()
        took, said = run(exe, "render", project, "--comp", "C0", "--frames", "0-15",
                         "--resolution", "quarter", "-o", destination / "f_####.png", "--json")
        frames = sorted(destination.glob("*.png"))
        assert len(frames)==16
        hashes = [hashlib.sha256(p.read_bytes()).hexdigest() for p in frames]
        entry.update(export_ms=took, render_ms=statistics.median(
            f["render_ms"] for f in json.loads(said)["frames"][2:]), hashes=hashes)
        shutil.rmtree(destination)
        try:
            entry.update(preview(exe, name, i))
        except Exception as error:
            import traceback
            traceback.print_exc()
            errors.append(repr(error))
        (out/"data.json").write_text(json.dumps(results, indent=2))
        print(name, i, {k:v for k,v in entry.items() if k != "hashes"}, flush=True)
assert all(r["hashes"] == results[names[0]][0]["hashes"] for data in results.values() for r in data)
assert not errors, errors
assert all((out/(n + "1")/"01_play.png").is_file() for n in names)
