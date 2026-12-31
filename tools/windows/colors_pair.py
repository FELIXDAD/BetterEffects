"""Probe the two released builds with our own ScriptUI and web panels on a disposable desktop."""
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import shutil
import sys
import threading
import time
import traceback

from bae_window import Bae
from close_one_panel import COLORS, WM_CLOSE, post
from extension_pages import make, where
from panel_checks import unsigned
from plugin_market import Market
from use_mouse import Mouse
from press_keys import press
from PIL import ImageGrab
import psutil

WORK = Path("work").resolve()
OUT = Path("results").resolve()
HITS = []
PAGE = """<!doctype html><meta charset="utf-8"><style>body{background:lime}</style>
<body>Click to open the loopback page<script>
const state = {}, url = @URL@;
function save() { cep.fs.writeFile(@FILE@, JSON.stringify(state)); }
try {
  localStorage.visits = String(Number(localStorage.visits || 0) + 1);
  state.visits = Number(localStorage.visits);
} catch(e) { state.storageError = String(e); }
save();
fetch(url + '/fetch').then(r=>r.text()).then(s=>state.fetched=s).catch(e=>state.fetchError=String(e)).then(save);
addEventListener('click', () => {
  state.clicked = true;
  try { const child = window.open(url + '/popup'); state.handle = !!child; }
  catch(e) { state.popupError = String(e); }
  save();
});
</script>"""

class Local(BaseHTTPRequestHandler):
    def do_GET(self):
        HITS.append(self.path)
        self.send_response(200)
        self.send_header("Access-Control-Allow-Origin", "*")
        self.send_header("Content-Type", "text/html")
        self.end_headers()
        self.wfile.write(b"<script>setTimeout(()=>window.close(),300)</script>" if self.path.endswith("/popup") else b"ok")


def wait(fn, seconds=10):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if result := fn():
            return result
        time.sleep(.18)
    return None


def browsers(base):
    found = {}
    for p in psutil.process_iter(["name"]):
        if (p.info["name"] or "").lower() != "msedgewebview2.exe":
            continue
        try:
            args = p.cmdline()
            if any(s.startswith("--type=") for s in args):
                continue
            for arg in args:
                if arg.startswith("--user-data-dir="):
                    folder = Path(arg.split("=", 1)[1].strip('"'))
                    if folder.is_relative_to(base):
                        found[p.pid] = [str(folder.relative_to(base)), "--allow-file-access-from-files" in args]
        except psutil.Error:
            continue
    return found


def text(file):
    return file.read_text(encoding="utf-8-sig", errors="replace") if file.exists() else ""


def configure(base, name):
    home = base / "home"
    (home / "config").mkdir(parents=True, exist_ok=True)
    (base / "app").mkdir(exist_ok=True)
    if name.startswith("script"):
        scripts = base / "app/Scripts/ScriptUI Panels"
        scripts.mkdir(parents=True, exist_ok=True)
        part = ""
        if "slow" in name:
            part = "this.add('statictext', undefined, 'First child'); $.sleep(2100);"
        if "draw" in name:
            part = """var item = this.add('button',[0,0,50,30],'Item');
item.onDraw=function(){ $.sleep(30000); };"""
        source = part + "\nthis.add('customButton', undefined, 'Probe');"
        if "fixed" in name:
            source = source.replace("customButton", "unregisteredProbe")
        if "button" in name:
            source = """var b = this.add('customButton',[8,8,168,60]), clicked = 0;
            b.preferredSize=[160,52];
            this.alignChildren=['left','top'];
            b.onClick=function(){clicked++;};
            b.addEventListener('click',function(){clicked+=10;});
            b.onDraw=function(state) {
                var g=this.graphics, p=g.newPath();
                g.ellipsePath(6,6,40,40);
                var color=state.leftButtonPressed?[1,0,0]:clicked===1?[0,1,0]:[0,0,1];
                g.fillPath(g.newBrush(g.BrushType.SOLID_COLOR,color),p);
                g.drawString('Count '+clicked,g.newPen(g.PenType.SOLID_COLOR,[1,1,1],1),56,15);
            };
            this.layout.layout(true);"""
        (scripts / "ZZProbe.jsx").write_text(source)
        return
    directory = home / "data/CEP/extensions/org.bae.cover"
    if not directory.exists():
        make(str(home), COLORS, "", 320)
    url = f"http://127.0.0.1:{server.server_port}/{name}"
    (directory / "green.html").write_text(PAGE.replace("@URL@", json.dumps(url)).replace(
        "@FILE@", json.dumps(str(directory / "green.txt"))))
    plugin = home / "plugins/com.example.probe/1.0.0"
    plugin.mkdir(parents=True, exist_ok=True)
    manifest = Path("plugins/examples/stagger/bae-plugin.toml").read_text().replace("stagger", "probe")
    (plugin / "bae-plugin.toml").write_text(manifest.replace("Stagger", "Probe BAE").replace('"write"', '"read"'))
    (plugin / "index.html").write_text('<!doctype html><body style="background:#ff00ff">BAE panel</body>')


@contextmanager
def session(base, version, name, row, forced=False):
    configure(base, name)
    exe = base / "app/bae.exe"
    src = next(Path("dist", version).rglob("bae.exe"))
    shutil.copy2(src, exe)
    for helper in src.parent.glob("*.exe"):
        if helper.name.lower() != "bae.exe":
            shutil.copy2(helper, exe.parent / helper.name)
    shots = OUT / name
    shots.mkdir(parents=True, exist_ok=True)
    home = base / "home"
    legacy = base / "app/bae.exe.WebView2"
    row["legacyBefore"] = legacy.is_dir()
    row["atLaunch"] = browsers(base)
    if forced:
        os.environ["WEBVIEW2_USER_DATA_FOLDER"] = str(base / "shared")
    try:
        app = Bae(str(exe), str(shots), {"appearance.language": "en",
                  "startup_repair.enable_home_screen": False}, home=str(home))
    finally:
        os.environ.pop("WEBVIEW2_USER_DATA_FOLDER", None)
    try:
        assert wait(app.endpoint, 25), "no endpoint"
        app.prepared(50 if name.startswith("script") else 1)
        app.front()
        mouse = Market(app, "") if name.startswith("script") else Mouse(app, "")
        # Don't call the scripting endpoint during a modal script or blocked browser creation.
        mouse.settle = lambda *args: time.sleep(.45)
        app.shot("start")
        yield app, mouse
    finally:
        row["atEnd"] = browsers(base)
        row["directories"] = [s for s in ["app/bae.exe.WebView2", "home/cache/cep", "home/cache/panels", "shared"] if (base/s).is_dir()]
        app.shot("end")
        if app.process.poll() is None:
            post(app, WM_CLOSE)
            if not wait(lambda: app.process.poll() is not None, 2):
                app.process.kill()
                app.process.wait(10)
        app.log.close()
        row["evidence"] = [s for s in text(shots / "bae.txt").splitlines()
                           if any(t in s.lower() for t in ("zzprobe.jsx", "custombutton", "unfinished-draw", "modal", "webview2",
                                                           "cannot open", "cep_views", "error:", "help."))][-16:]


def script(app, mouse, row):
    mouse.hand.click(mouse.middle("^Window$", (0, 20, 700, 50)))
    assert wait(mouse.menus, 4), "Window menu missing"
    from bae_window import C, U, W
    menu_window = mouse.menus()[0]
    handle = U.SendMessageW(menu_window, 0x01E1, 0, 0)  # MN_GETHMENU
    bounds = W.RECT()
    U.GetWindowRect(menu_window, C.byref(bounds))
    index = None
    for i in range(U.GetMenuItemCount(handle)):
        buf = C.create_unicode_buffer(256)
        U.GetMenuStringW(handle, i, buf, len(buf), 0x400)
        if buf.value.replace("&","").startswith("ZZProbe.jsx"):
            index = i
            break
    def locate():
        if index is not None:
            pos = W.RECT()
            if U.GetMenuItemRect(None, handle, index, C.byref(pos)):
                return [pos.left, pos.top, pos.right, pos.bottom]
        items = [item[1:] for h in mouse.menus() for item in mouse.inside(h) if item[0].startswith("ZZProbe.jsx")]
        return list(items[-1]) if items else None
    command = U.GetMenuItemID(handle, index) if index is not None else -1
    row["command"] = command
    row["menuItem"] = locate()
    assert row["menuItem"], "fixture missing from Window"
    l, t, r, b = row["menuItem"]
    if b > bounds.bottom - 20:
        # The native menu has scroll arrows. Hover over the lower one and
        # measure the row again instead of using the inaccessible UIA rectangle.
        mouse.hand.put(bounds.left+23, bounds.bottom-10)
        time.sleep(1.3)
        l, t, r, b = locate()
    row["afterScroll"] = [l,t,r,b]
    app.shot("reached-menu")
    if bounds.top < t < b and (t+b)/2 < bounds.bottom-18:
        mouse.hand.put((l+r)//2, (t+b)//2)
        time.sleep(.25)
        mouse.hand.click(((l+r)//2, (t+b)//2))
        row["activation"] = "mouse"
    else:
        press("Z")
        row["activation"] = "keyboard"
    started = lambda: "script ZZProbe.jsx: parsed in" in text(Path(app.log.name))
    if not wait(started, 5) and 0 < command <= 65535:
        if mouse.menus():
            press("Esc")
        time.sleep(.5)
        U.PostMessageW(app.window, 0x0111, command, None)
        row["activation"] = "native menu command"
    assert wait(started, 12), "script did not start"
    row["started"] = True
    start = time.monotonic()
    if "button" in row["name"]:
        def spot(color):
            # Other parts of the desktop can use the same primary colour.
            from PIL import ImageChops, Image
            pic = ImageGrab.grab().convert("RGB")
            diff = ImageChops.difference(pic, Image.new("RGB",pic.size,color))
            a,b,c = diff.split()
            mask = ImageChops.lighter(ImageChops.lighter(a,b),c).point(lambda v: 255 if v < 8 else 0)
            for y in range(10, pic.height-10, 10):
                for x in range(10, pic.width-10, 10):
                    if not mask.getpixel((x,y)):
                        continue
                    tile = mask.crop((x-46,y-46,x+46,y+46))
                    box = tile.getbbox()
                    if box and 920 <= tile.histogram()[255] <= 1500 and all(36 <= z <= 42 for z in [box[2]-box[0],box[3]-box[1]]):
                        return (box[0]+x-46,box[1]+y-46,box[2]+x-46,box[3]+y-46)
            return None
        box = wait(lambda: spot((0,0,255)), 8)
        assert box, "no blue ellipse"
        x, y = (box[0]+box[2])//2, (box[1]+box[3])//2
        app.shot("blue")
        mouse.hand.go((x, y))
        mouse.hand.event(2)
        try:
            assert wait(lambda: spot((255,0,0)), 4), "no pressed ellipse"
            app.shot("red")
        finally:
            mouse.hand.event(4)
        assert wait(lambda: spot((0,255,0)), 4), "no single-click green ellipse"
        app.shot("green")
        letters = ImageGrab.grab((x+28,y-16,x+112,y+16)).convert("RGB")
        row["white"] = sum(min(pixel) >= 205 for pixel in letters.getdata())
        assert row["white"] > 8, "missing button label"
        return
    row["samples"] = []
    for i, delay in enumerate([1.3, 2.4]):
        time.sleep(delay)
        app.shot(f"script-{i}")
        if i == 1:
            row["dialog"] = sorted(mouse.names("(?i)ZZProbe|unregistered|ScriptUI|Running Script|unknown control|unable to execute|Cancel|^OK$"))
        names = [s[0] for s in mouse.panels.read() if any(part in s[0] for part in
                 ("Running Script", "Cancel", "First child", "unknown ScriptUI", "Unable to execute", "OK"))]
        row["samples"].append([round(time.monotonic()-start, 2), names, "ended with an error" in text(Path(app.log.name))])
    press("Esc")
    time.sleep(.9)
    app.shot("escape")
    if mouse.rects("^OK$"):
        mouse.hand.click(mouse.middle("^OK$"))
        time.sleep(.4)
    if "fixed" not in row["name"]:
        return
    mouse.menu("Help", "About BAE")
    time.sleep(.8)
    row["afterHelp"] = list(mouse.names("^(About|Preferences|Running Script|Cancel|OK|BetterEffects|BAE)"))
    app.shot("help")
    press("Esc")
    assert not any("Running Script" in s for s in row["dialog"]), "modal still present"
    assert any("unregisteredprobe" in s.lower() for s in row["dialog"]), row["dialog"]
    assert any("About" in s or "BetterEffects" in s or s == "OK" for s in row["afterHelp"]), row["afterHelp"]


def open_page(app, mouse, base, name, kind, row):
    app.front()
    green = kind == "cep"
    file = base / "home/data/CEP/extensions/org.bae.cover/green.txt"
    if green and not row["legacyBefore"]:
        file.unlink(missing_ok=True)
    def read():
        try:
            return json.loads(text(file))
        except ValueError:
            return {}
    def visible():
        box, count = where(ImageGrab.grab(), (0,255,0) if green else (255,0,255))
        return box if count > 10000 else None
    item = row[kind] = {"before": browsers(base)}
    box = wait(visible, 3) if green and row["legacyBefore"] else None
    item["restored"] = bool(box)
    if not box:
        mouse.menu("Window", "Extensions", "Cover green" if green else "Probe BAE")
        box = wait(visible, 8)
    item.update(box=box, processes=browsers(base))
    app.shot(kind)
    if green and box:
        wait(lambda: "fetched" in read() or "fetchError" in read(), 4)
        l,t,r,b = box
        mouse.hand.click(((l+r)/2, (t+b)/2))
        wait(lambda: read().get("clicked"), 3)
        time.sleep(1)
        item["js"] = read()
        item["requests"] = [s for s in HITS if s.startswith(f"/{name}/")]
        app.shot("clicked")
    if not box:
        item["failed"] = True
    (OUT / name / "partial.json").write_text(json.dumps(row))


def launch(name, version, order, base, forced=False, hold=None):
    row = {"name": name, "version": version, "forced": forced}
    if time.time() > float(os.environ.get("TEST_END", "inf")):
        print("Time limit; no new application", name, flush=True)
        return
    print("BEGIN", name, flush=True)
    try:
        with session(base, version, name, row, forced) as (app, mouse):
            if order == "script":
                script(app, mouse, row)
            else:
                for kind in order:
                    if kind == "market":
                        try:
                            app.front()
                            if order[0] == "market":
                                mouse = Market(app, "")
                                mouse.settle = lambda *args: time.sleep(.45)
                                mouse.open_market()
                            else:
                                mouse.menu("Window", "Plug-in Market")
                                time.sleep(2)
                            row["market"] = browsers(base)
                            app.shot("market")
                            if order[0] == "market":
                                mouse.close_market()
                                mouse = Mouse(app, "")
                                mouse.settle = lambda *args: time.sleep(.45)
                        except Exception:
                            row["marketError"] = traceback.format_exc()
                            press("Esc")
                        continue
                    open_page(app, mouse, base, name, kind, row)
                if hold is not None:
                    # Stretch only the lifetime of the browser started by our own test host.
                    pids = [p for p, (s, _) in browsers(base).items() if "bae.exe.webview2" in s.lower()]
                    assert len(pids) == 1, pids
                    process = psutil.Process(pids[0])
                    assert process.parent().pid == app.process.pid
                    process.suspend()
                    hold.append(process)
                    app.process.kill()
                    app.process.wait(8)
    except Exception:
        row["error"] = traceback.format_exc()
    print(json.dumps(row), flush=True)
    with (OUT / "rows.jsonl").open("a", encoding="utf-8") as f:
        print(json.dumps(row), file=f)


def resume(process):
    try:
        process.resume()
    except psutil.NoSuchProcess:
        pass


def run(key):
    for version in (("fixed",) if "fixed" in key else ("14", "15")):
        if key == "upgrade" and version == "14":
            continue
        name = f"{key}-{version}"
        base = WORK / name
        if key.startswith("script"):
            launch(name, version, "script", base)
        elif key in ("upgrade", "residual"):
            hold = [] if key == "residual" else None
            try:
                launch(f"seed-{name}", "14", ["cep"], base, hold=hold)
                if hold:
                    threading.Timer(14, resume, args=(hold[0],)).start()
                else:
                    wait(lambda: not browsers(base), 10)
                launch(name, version, ["cep"], base)
            finally:
                for proc in hold or []:
                    resume(proc)
        else:
            order = ["bae", "cep"] if key.endswith("bae") else ["cep", "bae"]
            if key == "normal-cep":
                order = ["market", "cep", "bae"]
            if key == "normal-bae":
                order.append("market")
            if key == "fresh":
                order = ["market", "cep"]
            launch(name, version, order, base, forced=key.startswith("shared"))


if __name__ == "__main__":
    assert not os.getenv("WEBVIEW2_USER_DATA_FOLDER")
    OUT.mkdir(exist_ok=True)
    previous = unsigned("1")
    try:
        with ThreadingHTTPServer(("127.0.0.1", 0), Local) as server:
            threading.Thread(target=server.serve_forever, daemon=True).start()
            for key in sys.argv[1:]:
                run(key)
            server.shutdown()
    finally:
        unsigned(previous)
    if "script-fixed-button" in sys.argv:
        rows = [json.loads(line) for line in (OUT / "rows.jsonl").read_text().splitlines()]
        fixed = [row for row in rows if row["version"] == "fixed"]
        assert len(fixed) == 2 and not any("error" in row for row in fixed), fixed
