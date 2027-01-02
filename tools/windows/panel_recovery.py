"""Start with a slow docked panel, kill the window, click the next one and retry.

    python tools/windows/panel_recovery.py path/to/bae.exe unused_output_folder

For an isolated Windows test desktop and a writable test installation only.
"""

import ctypes as C
import json
import os
from pathlib import Path
import sys
import time

from bae_window import Bae, U, W, click, press, until
from press_keys import Panels
from resident_wait import expect, popup
from use_mouse import Hand

# $.sleep is a no-op in some engines. Use the script's clock so the entire
# delay happens inside initialization, not a later page event or timer.
STALL = """
if (!(new File(%s)).exists) {
    var start = new Date().getTime();
    while (new Date().getTime() - start < 60000) {
        for (var i = 0; i < 500000; i++) {}
    }
}
"""
READY = """
this.add("button", undefined, "Panel started");
var ready = new File(%s);
if (!ready.open("w")) throw Error("cannot mark startup");
ready.write("ready");
ready.close();
"""


def click_file(bae, start):
    rect = W.RECT()
    hand = Hand()
    U.SetForegroundWindow(bae.window)
    expect("menu bar", lambda: U.GetMenuItemRect(bae.window, U.GetMenu(bae.window), 0, C.byref(rect)))
    hand.put((rect.left + rect.right) // 2, (rect.top + rect.bottom) // 2)
    hand.press()
    hand.release()
    expect("File menu", lambda: popup(bae))
    elapsed = time.monotonic() - start
    print(f"second process launch to first menu click confirmed: {elapsed:.3f}s", flush=True)
    bae.shot("first click")
    press(0x1B)
    expect("menu dismissal", lambda: not popup(bae))
    return elapsed


def run(exe, out, script):
    home = out / "home"
    (home / "config").mkdir(parents=True)
    (home / "state").mkdir()
    key = "scriptui." + script.name.encode().hex()
    layout = {"root": {"frame": {"id": 1, "tabs": [key], "active": 0}}}
    state = {"active": "motion", "current": {"motion": layout}}
    (home / "state/workspaces.json").write_text(json.dumps({
        "kind": "bae-workspaces", "version": 1, "data": state}))
    settings = {"startup_repair.enable_home_screen": False, "appearance.language": "en",
                "updates.check_automatically": False, "updates.install_automatically": False,
                "previews.cache_frames_when_idle": False, "appearance.show_coachmarks": False,
                "scripting_expressions.allow_scripts_to_write_files": True}
    os.environ["BAE_LANG"] = "en"
    ready = out / "ready.txt"
    for attempt in ("stalled", "held", "automatic", "slow-zh"):
        if attempt == "slow-zh":
            # A clean session with one known slow panel, in the other locale.
            (home / "state/slow-panels.json").write_text(json.dumps([key]))
            os.environ["BAE_LANG"] = "zh-CN"
            settings.update({"appearance.language": "zh-CN", "appearance.interface_size": "150"})
        shots = out / attempt
        shots.mkdir()
        started = time.monotonic()
        bae = Bae(str(exe), str(shots), settings, home=str(home))
        print(attempt, f"window visible after {time.monotonic() - started:.3f}s", flush=True)
        try:
            if attempt == "stalled":
                def slow():
                    log = (shots / "bae.txt").read_text(encoding="utf-8", errors="replace")
                    return any("ScriptUI initialization" in line and "3s" in line and script.name in line
                               for line in log.splitlines())

                assert until(slow, 75, "named watchdog report")
                assert bae.process.poll() is None
                bae.shot("blocked in panel")
                bae.process.kill()
                bae.process.wait(timeout=10)
                assert (home / "state/session-running").exists()
                continue
            if attempt == "held":
                elapsed = click_file(bae, started)
            if attempt in ("held", "slow-zh"):
                panels = Panels(bae.window)
                label = "Open Panel" if attempt == "held" else "打开面板"
                buttons = until(lambda: [r for r in panels.read() if r[0] == label],
                                25, "manual retry button")
                bae.shot("held in original dock")
                assert buttons and not ready.exists()
                if attempt == "held":
                    (out / "retry").touch()
                _, left, top, right, bottom = buttons[0]
                click((left + right) / 2, (top + bottom) / 2)
            assert until(lambda: ready.exists() and ready.read_text() == "ready", 30, attempt)
            assert until(lambda: key not in json.loads((home / "state/slow-panels.json").read_text()),
                         15, "successful retry recorded")
            bae.shot("running")
            U.PostMessageW(bae.window, 0x10, 0, 0)
            assert bae.process.wait(timeout=45) == 0
            ready.unlink()
            print(attempt, "opened and closed normally", flush=True)
        finally:
            if bae.process.poll() is None:
                bae.shot("failure")
                bae.process.kill()
                bae.process.wait(timeout=10)
            bae.log.close()
    assert elapsed <= 2, f"startup click took {elapsed:.3f}s"


if __name__ == "__main__":
    exe, out = [Path(p).resolve() for p in sys.argv[1:]]
    out.mkdir()
    script = exe.parent / "Scripts/ScriptUI Panels/SlowStartup.jsx"
    script.parent.mkdir(parents=True, exist_ok=True)
    with script.open("x", encoding="utf-8") as file:
        file.write(STALL % json.dumps((out / "retry").as_posix()))
        file.write(READY % json.dumps((out / "ready.txt").as_posix()))
    try:
        run(exe, out, script)
    finally:
        script.unlink()
