"""export_time.py <folder with one folder for each version> <out>: the same small comp exported from BAE's window and by `bae render`,
with every version, step by step: how long, and how busy BAE is while nobody does anything. Numbers only."""
import glob, gzip, json, os, subprocess, sys, time
sys.path.insert(0, os.path.join(os.getcwd(), "tools", "windows")); sys.stdout.reconfigure(encoding="utf-8", errors="replace")
import psutil
from PIL import Image
from bae_window import Bae
from bae_window import until
from use_mouse import Mouse
from presets import ask
COMP = 'var c = null; for (var i = 1; i <= app.project.numItems; i++) if (app.project.item(i).name == "MOUSE") c = app.project.item(i);\n'
MOST = 100
say = lambda *a: print(*a, flush=True)
def busy(bae, seconds=5):
    """Processors BAE keeps busy, on average."""
    p = psutil.Process(bae.process.pid); a = p.cpu_times(); time.sleep(seconds); b = p.cpu_times(); return round((b.user + b.system - a.user - a.system) / seconds, 2)
def version(name, exe, out):
    os.makedirs(out, exist_ok=True); picture = os.path.join(out, "picture.png"); Image.new("RGB", (120, 90), (255, 140, 0)).save(picture)
    project = os.path.join(out, "eyes.aep")
    with gzip.open(os.path.join("crates", "bae-interop-ae", "tests", "aep", "eyes.aep.gz")) as packed, open(project, "wb") as to: to.write(packed.read())
    home = os.path.join(out, "home"); os.makedirs(os.path.join(home, "config"), exist_ok=True)
    with open(os.path.join(home, "config", "preferences.json"), "w") as file: json.dump({"kind": "bae-preferences", "version": 1, "data": {"previews.cache_frames_when_idle": False}}, file)
    package = glob.glob(os.path.join(os.path.dirname(exe), "market", "packages", "org.bae.halftone-*.baeplugin"))
    if package: say(name, "halftone:", subprocess.run([exe, "plugin", "install", package[0]], capture_output=True, text=True, env={**os.environ, "BAE_HOME": home}).stdout.strip()[:80])
    bae = Bae(exe, out, home=home); until(bae.endpoint, 60, "endpoint"); bae.prepared(); bae.front(); d = Mouse(bae, picture); d.open(project); bae.front(); d.scene(); d.ready(); say(name, "idle after the scene is made, processors busy:", busy(bae))
    rows = {}
    def export(what, asked):
        movie = os.path.join(out, f"{what} {'asked' if asked else 'quiet'}.mp4"); path = json.dumps(movie.replace("\\", "/"))
        ask(d, COMP + f"var q = app.project.renderQueue; while (q.numItems) q.item(1).remove(); var r = q.items.add(c); r.timeSpanStart = 0.4; r.timeSpanDuration = 0.8; r.outputModule(1).file = new File({path}); 'set'")
        d.settle()
        if not d.rects("^Render$"): d.menu("Window", "Render Queue"); d.settle()
        box = d.rects("^Render$")[0]; d.hand.click(((box[0] + box[2]) / 2, (box[1] + box[3]) / 2)); began = time.time(); status = lambda: str(ask(d, "app.project.renderQueue.item(1).status == RQItemStatus.DONE")).lower() == "true"
        took, size, since = None, -1, began; use = psutil.Process(bae.process.pid); cpu = sum(use.cpu_times()[:2])
        while time.time() - began < MOST:
            time.sleep(.5)
            if asked:
                if status(): took = time.time() - began; break
                continue
            # (Nobody asks BAE anything: the file stops growing. Then it is asked once, and again every 10 s.)
            now = os.path.getsize(movie) if os.path.isfile(movie) else -1
            if now != size: size, since = now, time.time()
            elif now > 0 and time.time() - since > 4 and int(time.time() - since) % 10 == 4 and status(): took = since - began; break
        cpu = sum(use.cpu_times()[:2]) - cpu; bae.shot(f"{what} {'asked' if asked else 'quiet'}")
        rows[what, asked] = took; say(f"{name:8} {what:10} {'asked every 0.5 s' if asked else 'left alone':18} {'more than ' + str(MOST) if took is None else round(took, 1)} s, processor {cpu:.0f} s, file {os.path.getsize(movie) if os.path.isfile(movie) else 0}")
        if took is None: until(status, 90, None)
        d.settle()
    export("scene", False); export("scene", True)
    d.ready('c.layer("Red").selected = true'); d.menu("Effect", "Stylize", "Halftone"); d.settle(); say(name, "effects:", ask(d, COMP + 'var f = c.layer("Red").property("Effects"), s = []; for (var i = 1; i <= f.numProperties; i++) s.push(f.property(i).name); s.join()'))
    export("halftone", False); export("halftone", True)
    ask(d, COMP + 'c.layer("Red").property("Effects").property("Halftone").property("Dot Size").setValue(40); 1'); d.settle(); say(name, "idle, processors busy:", busy(bae)); export("dots 40", False); export("dots 40", True)
    saved = os.path.join(out, "saved.bae"); ask(d, f"app.project.save(new File({json.dumps(saved.replace(chr(92), '/'))})); 'saved'"); time.sleep(2); bae.process.kill(); time.sleep(1)
    waits = open(os.path.join(out, "bae.txt"), encoding="utf-8", errors="replace").read().count("for the GPU to do"); say(name, "times a part waited 2 s for the card:", waits)
    for turn in range(2):
        began = time.time(); r = subprocess.run([exe, "render", saved, "--comp", "MOUSE", *RANGE, "-o", os.path.join(out, f"cli{turn}.mp4")], capture_output=True, text=True, encoding="utf-8", errors="replace", env={**os.environ, "BAE_HOME": home}, timeout=200); say(f"{name:8} bae render, 20 frames: {time.time() - began:.1f} s, ended with {r.returncode} {r.stderr[-200:] if r.returncode else ''}")
RANGE = ["--frames", "10-29"]
if __name__ == "__main__":
    folder, out = map(os.path.abspath, sys.argv[1:3])
    for name in sorted(os.listdir(folder)):
        exe = os.path.join(folder, name, "bae.exe")
        try: version(name, exe, os.path.join(out, name))
        except Exception as e: say(name, "STOPPED:", repr(e)[:400])
        subprocess.run(["taskkill", "/F", "/IM", "bae.exe"], capture_output=True); time.sleep(2)
