"""Run from the checkout root with the unmodified Windows release executable."""
import ctypes as C
from ctypes import wintypes as W
import json
import os
from pathlib import Path
import sys
import time

sys.path.insert(0, str(Path.cwd() / "tools/windows"))
from PIL import ImageGrab
from seal_ui import Desktop, mid, wait, U

exe = Path(sys.argv[1]).resolve(strict=True)
out = Path(sys.argv[2]).resolve()
out.mkdir(parents=True, exist_ok=True)
os.environ.update(SEAL_LANG="en", BAE_LANG="en", BAE_GPU_VALIDATION="0")
d = Desktop(exe, out)
settings = d.home / "config/preferences.json"
settings.write_text(json.dumps({"kind":"bae-preferences", "version":1, "data":{
    "appearance.language":"en", "appearance.skin":"adobe", "appearance.color_theme":"darkest",
    "startup_repair.enable_home_screen":False, "memory_cpu.performance_level_asked":True,
    "agent.mcp_endpoint":True, "updates.check_automatically":False,
    "updates.install_automatically":False, "previews.cache_frames_when_idle":False,
}}), encoding="utf-8")
results = {}


def foreground():
    assert d.app.process.poll() is None and U.GetForegroundWindow() == d.app.window, "Lost BAE focus"


def shot(name):
    time.sleep(1.1)
    foreground()
    rect = W.RECT()
    assert U.GetWindowRect(d.app.window, C.byref(rect))
    box = (max(rect.left, 0), max(rect.top, 0), min(rect.right, U.GetSystemMetrics(0)),
           min(rect.bottom, U.GetSystemMetrics(1)))
    image = ImageGrab.grab(bbox=box).convert("RGB")
    image.save(out / (name + ".png"))
    colors = {rgb: n for n, rgb in image.getcolors(image.width * image.height)}
    results[name] = {key: colors.get(value, 0) for key,value in
                     [("classic", (29,29,29)), ("slate", (32,32,34))]}
    print(name, results[name], flush=True)


def click(pattern, height=0):
    def boxes():
        return sorted([r for r in d.find(pattern) if r[3]-r[1] >= height and r[2]-r[0] >= 40],
                      key=lambda r: (r[1], r[0]))
    candidates = wait(boxes, pattern, 18)
    foreground()
    print("Target", pattern, candidates, flush=True)
    d.click(mid(candidates[0]))


def current():
    try:
        return json.loads(settings.read_text(encoding="utf-8"))["data"].get("appearance.skin","adobe")
    except (OSError, KeyError, ValueError):
        return None


def choose(prefix, title, skin_id):
    foreground()
    d.menu("Edit", "Preferences", "Appearance")
    click(r"^Change(?:\.\.\.|…)?$")
    d.box("^Duplicate as Custom Skin$", seconds=25)
    d.box("^Classic$")
    time.sleep(2)
    shot(prefix + "-picker")
    click("^" + title + "$", 48)
    time.sleep(1)
    shot(prefix + "-choice")
    print("Close controls", d.find("^Close$"), flush=True)
    foreground()
    d.key("Esc")
    wait(lambda: not d.find("^Duplicate as Custom Skin$"), "closed picker", 20)
    shot(prefix + "-preferences")
    d.tap("^OK$", -1)
    wait(lambda: current() == skin_id, "saved skin " + skin_id, 24)
    shot(prefix)
    assert d.app.process.pid == pid
    results[prefix]["id"] = current()


try:
    d.open()
    pid = d.app.process.pid
    shot("initial")
    choose("selected", "BAE", "bae-slate")
    choose("restored", "Classic", "adobe")
    assert results["selected"]["slate"] > results["initial"]["slate"] + 500
    assert results["restored"]["classic"] > results["selected"]["classic"] + 500
    print("Classic -> BAE -> Classic, same process and preferences verified", flush=True)
except Exception:
    if d.app and d.app.process.poll() is None and U.GetForegroundWindow() == d.app.window:
        shot("failure")
        print("Visible controls", [row[0] for row in d.rows()][-100:], flush=True)
    raise
finally:
    (out / "skin-switch.json").write_text(json.dumps(results, indent=2), encoding="utf-8")
    d.stop()
