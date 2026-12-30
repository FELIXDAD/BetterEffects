"""Use the uninstrumented release build. Track input and completion independently."""
import ctypes
import json
import os
from pathlib import Path
import sys
import threading
import time
import traceback

from bae_window import CTRL, U, key, until
from panels_remember import ready
from press_keys import press
from save_window import choose


def title(bae):
    s = ctypes.create_unicode_buffer(512)
    U.GetWindowTextW(bae.window, s, len(s))
    return s.value


def measure(exe, out, file):
    out.mkdir(exist_ok=True, parents=True)
    bae, d = ready(exe, str(out), comp=False)
    try:
        choose(bae, file)
        assert until(lambda: len(bae.comps()) >= 30, 180, "30 compositions")
        d.settle()
        press("Esc")
        d.settle()
        label = "Edited" + str(time.time_ns() % 10000000)
        print(d.script('var c; for (var i = 1; i <= app.project.numItems; i++) { '
                       'if (app.project.item(i) instanceof CompItem) { c = app.project.item(i); break; } }'
                       'c.openInViewer(); c.layer(1).name = "' + label + '"; c.layer(1).name;')[:240])
        d.settle()
        bae.shot("ready")
        assert "*" in title(bae), title(bae)
        rows = d.rects(r"^Layer \d+ “.+”$")
        assert len(rows) >= 2, rows
        def name(row):
            left, top, right, bottom = row
            return left + min(40, (right-left)/2), (top+bottom)/2
        x, y = name(rows[1])
        d.hand.click(name(rows[0]))
        d.settle()
        selected = lambda: json.loads(d.selection())["layers"]
        old = selected()
        assert len(old) == 1, old
        d.hand.go((x, y))
        d.settle()
        modified = file.stat().st_mtime_ns
        times = {}

        def watch():
            while time.perf_counter() - start < 90:
                try:
                    if file.stat().st_mtime_ns != modified:
                        times.setdefault("disk", time.perf_counter() - start)
                except FileNotFoundError:
                    pass
                if "*" not in title(bae) and "disk" in times:
                    times["title"] = time.perf_counter() - start
                    return
                if time.perf_counter() - start > .85 and "shot" not in times:
                    times["shot"] = time.perf_counter() - start
                    bae.shot("saving")
                time.sleep(.01)

        key(CTRL)
        time.sleep(.05)
        start = time.perf_counter()
        key(ord("S"))
        key(ord("S"), True)
        key(CTRL, True)
        monitor = threading.Thread(target=watch, daemon=True)
        monitor.start()
        time.sleep(.02)
        d.hand.event(2)
        time.sleep(.04)
        d.hand.event(4)
        while time.perf_counter() - start < 60:
            now = selected()
            if len(now) == 1 and now != old:
                times["selection"] = time.perf_counter() - start
                break
            time.sleep(.005)
        monitor.join()
        d.settle()
        bae.shot("saved")
        print("Release Ctrl+S (ms)", file.suffix, {k: round(v*1000, 1) for k,v in times.items()}, flush=True)
        assert {"disk", "title", "selection"} <= times.keys()
    finally:
        bae.process.kill()
        bae.process.wait(20)


if __name__ == "__main__":
    failed = []
    for suffix in ("bae", "aep"):
        try:
            measure(os.path.abspath(sys.argv[1]), Path(sys.argv[2]) / suffix,
                    Path(os.environ["FEEDBACK_DIR"]) / ("Scene." + suffix))
        except Exception:
            failed.append(suffix)
            traceback.print_exc()
    assert not failed, failed
