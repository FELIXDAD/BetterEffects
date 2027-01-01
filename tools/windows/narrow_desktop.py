"""Use the measured release program and the official signed catalog on an isolated desktop."""
import ctypes as C
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess as sp
import sys
import time
import traceback

assert sys.platform == "win32" and os.environ.get("GITHUB_ACTIONS") == "true"
from bae_window import Bae, U, W
from press_keys import Panels
from PIL import ImageGrab

exe = Path("programs/narrow/bae.exe").resolve()
receipts = json.loads(Path("receipts/difference.json").read_text())
record = receipts["after"]
assert record["size"] - receipts["before"]["size"] == receipts["increase"] <= 12000
assert record["sha256"] == "10ab6e8fc9024b49f71dd2846bd566a77ead5030348574cab5775b9c0d955a79"
assert hashlib.sha256(exe.read_bytes()).hexdigest() == record["sha256"]
assert sp.check_output(["git", "rev-parse", "HEAD^"], text=True).strip() == record["commit"]
print(record)
out = Path("proof")
out.mkdir()
catalog = Path("catalog4")
signed = sp.check_output(["git", "-C", str(catalog), "show", "HEAD:catalog.signed"])
assert hashlib.sha256(signed).hexdigest() == "bc9470da70fbaef5b3459c80ef155936cbf5102689ccbfaa89f8d9b1b4aa0ae2"
assert b"version 4" in signed.splitlines()[:5]
print("Worktree checkout matched signed bytes:", (catalog / "catalog.signed").read_bytes() == signed)
prefs = {
    "appearance.language": "zh-CN", "appearance.color_theme": "darkest", "appearance.interface_size": "100",
    "appearance.skin": "adobe", "memory_cpu.performance_level_asked": True,
    "updates.check_automatically": False, "updates.install_automatically": False,
    "startup_repair.enable_home_screen": False, "previews.cache_frames_when_idle": False,
    "memory_cpu.performance_level": "high", "appearance.show_coachmarks": False,
    "agent.mcp_endpoint": False,
}
def setup(w):
    base = Path(os.environ["RUNNER_TEMP"]) / f"desktop-{w}"
    home = base / "portable"
    os.environ.update(HOME=str(base), BAE_HOME=str(home), BAE_LANG="zh-CN", BAE_LEVEL="high")
    cache = home / "cache/market"
    (cache / "pictures").mkdir(parents=True)
    (home / "config").mkdir()
    (home / "state").mkdir()
    (cache / "catalog.signed").write_bytes(signed)
    for p in (catalog / "pictures").rglob("*"):
        if p.is_file():
            shutil.copyfile(p, cache / "pictures" / hashlib.sha256(p.read_bytes()).hexdigest())
    def frame(i, name):
        return {"frame": {"id": i, "tabs": [name], "active": 0}}
    split = {"axis": "Row", "sizes": [w, U.GetSystemMetrics(0) - 6 - w],
             "children": [frame(1, "plugin_market"), frame(2, "composition")]}
    layout = {"root": {"split": split}}
    cfg = {"active": "motion", "current": {"motion": layout}}
    for name, kind, data in [("workspaces","bae-workspaces",cfg),
                             ("window","bae-window-state",{"maximized":True})]:
        (home / f"state/{name}.json").write_text(json.dumps({"kind":kind,"version":1,"data":data}))
    return Bae(str(exe), str(base), settings=prefs, home=str(home))

def check(w):
    app = setup(w)
    path = out / f"windows-{w}"
    try:
        app.front()
        access = Panels(app.window)
        origin = W.POINT(0,0)
        U.ClientToScreen(app.window, C.byref(origin))
        U.SetCursorPos(U.GetSystemMetrics(0)-105, 300)
        end = time.monotonic() + 40
        title = "Agent 小伙伴"
        dest = "装好以后在 首选项 > 外观 > 响应动效"
        while time.monotonic() < end:
            rows = access.read()
            if any(name == title and x2 > x and y2 > y for name,x,y,x2,y2 in rows):
                break
            time.sleep(.65)
        time.sleep(3)
        rows = [r for r in access.read() if r[3] > r[1] and r[4] > r[2]]
        ImageGrab.grab().save(path.with_suffix(".png"))
        scale = app.scale()
        names = {r[0]:r[1:] for r in rows if r[1] < origin.x + w*scale}
        evidence = {"binary":record,"screen_scale":scale,"origin":[origin.x,origin.y],
                    "target":w,"widgets":names}
        path.with_suffix(".json").write_text(json.dumps(evidence,ensure_ascii=False,indent=2))
        print(w, scale, origin.x, origin.y, list(names.items())[:50])
        assert U.GetForegroundWindow() == app.window
        card = names[title]
        install = names["安装 " + title]
        file = names["从文件安装..."]
        search = names["搜索"]
        assert dest in names, [x for x in names if "装好" in x]
        width = (card[2]-card[0])/scale + 46 + (177 if w>=560 else 0)
        print("Measured panel width from card", width)
        assert abs(width-w)<.6, (width,w)
        assert card[0] <= install[0] < install[2] <= card[2]
        assert card[1] <= install[1] < install[3] <= card[3]
        assert (search[3]<file[1]) == (w<420)
        assert search[3]<file[1] or search[2]<file[0]
        if w<560:
            assert names["种类"][2] < search[0]
        else:
            assert "全部插件" in names and "种类" not in names
        print("PASS",w)
    finally:
        U.PostMessageW(app.window,0x10,0,None)
        try:
            app.process.wait(timeout=20)
        except sp.TimeoutExpired:
            app.process.terminate()
            app.process.wait(timeout=15)
        app.log.close()

failed = []
for width in (320,420,560):
    try:
        check(width)
    except Exception:
        traceback.print_exc()
        failed.append(width)
assert not failed, failed
