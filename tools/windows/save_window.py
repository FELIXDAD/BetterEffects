"""Time a real Ctrl+S followed by pointer input on the test runner."""
import json
import os
import re
import sys
import time
import traceback
from pathlib import Path

from bae_window import until, write
from panels_remember import ready
from press_keys import VK, press, send


def choose(bae, path):
    press("Ctrl+O")
    assert until(bae.dialog, 30, None)
    time.sleep(1)
    write(str(path.resolve()))
    time.sleep(.5)
    press("Enter")
    assert until(lambda: not bae.dialog(), 30, None)


def check(exe, out, file):
    out.mkdir(exist_ok=True, parents=True)
    bae, d = ready(exe, str(out), comp=False)
    log = Path(bae.log.name)
    try:
        choose(bae, file)
        assert until(lambda: len(bae.comps()) >= 30, 180, "30 compositions")
        d.settle()
        press("Esc")
        d.settle()
        print(d.script('var c; for (var i = 1; i <= app.project.numItems; i++) { '
                       'if (app.project.item(i) instanceof CompItem) { c = app.project.item(i); break; } }'
                       'c.layer(1).name = "Edited"; c.layer(1).name;')[:300])
        d.settle()
        bae.shot("ready")
        modified = file.stat().st_mtime_ns
        read = lambda: log.read_text(encoding="utf-8", errors="replace")
        # SendInput: press S with Ctrl already down. Keep moving the pointer
        # until the window accepts a movement after dispatching the save.
        send(VK["Ctrl"], False)
        start = time.time_ns() // 1000
        send(VK["S"], False)
        send(VK["S"], True)
        send(VK["Ctrl"], True)
        x, y = bae.at((.48, .36))
        i = 0
        shot = False
        while time.time_ns() // 1000 - start < 180_000_000:
            i += 1
            d.hand.put(x + i % 20, y)
            time.sleep(.01)
            if not shot and time.time_ns() // 1000 - start > 850_000:
                bae.shot("saving")
                shot = True
            if i % 10 == 0 and file.exists() and file.stat().st_mtime_ns != modified:
                break
        d.hand.put(x + 25, y)
        d.settle()
        bae.shot("done")
        events = [(int(t), thread, name) for t, thread, name in re.findall(
            r'SAVE (\d+) (\S+) ([\w-]+)', read()) if int(t) >= start]
        print(file.suffix, [(round((t-start)/1000, 2), thread, name)
                            for t, thread, name in events if name != "cursor"], flush=True)
        returned = next(t for t, _, name in events if name == "dispatch-return")
        moved = next(t for t, _, name in events if name == "cursor" and t >= returned)
        print("Ctrl+S to first cursor event after dispatch (ms)", (moved-start)/1000, flush=True)
        assert file.stat().st_mtime_ns != modified
    finally:
        bae.process.kill()


if __name__ == "__main__":
    failures = []
    for suffix in ("bae", "aep"):
        try:
            check(os.path.abspath(sys.argv[1]), Path(sys.argv[2]) / suffix,
                  Path(os.environ["FEEDBACK_DIR"]) / ("Scene." + suffix))
        except Exception:
            failures.append(suffix)
            traceback.print_exc()
    assert not failures, failures
