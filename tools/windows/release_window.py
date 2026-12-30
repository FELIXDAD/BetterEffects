"""Use the uninstrumented release build. Track input and completion independently."""
import ctypes
import json
import os
from pathlib import Path
import sys
import threading
import time
import traceback

from bae_window import CTRL, U, key, until, write
from panels_remember import ready
from press_keys import press
from save_window import choose


def title(bae):
    s = ctypes.create_unicode_buffer(512)
    U.GetWindowTextW(bae.window, s, len(s))
    return s.value


def drag_and_type(bae, d, file):
    # A separate save. Keep edits after the hotkey observable in both the
    # window title and a script query. The save itself must finish on disk.
    made = d.script("""
        var c = app.project.activeItem, probe = [];
        for (var n=1; n<=3; ++n) {
            var effect = c.layer(n).property("ADBE Effect Parade").addProperty("BAE Probe " + n);
            probe.push(effect.matchName);
        }
        c.layer(1).name = "BeforeDrag";
        probe.join(",");
    """)
    print("Three test effects:", made[:400], flush=True)
    assert all("BAE Probe " + str(i) in made for i in range(1,4)), made[:400]
    d.settle()
    bar = d.rect("“BeforeDrag” · Duration Bar$")
    x, y = (bar[0]+bar[2])/2, (bar[1]+bar[3])/2
    d.hand.go((x, y))
    d.settle()
    assert "*" in title(bae), title(bae)
    before = file.stat().st_mtime_ns
    stamps, latencies = {}, []
    stop = threading.Event()
    entered = threading.Event()
    def probe():
        result = ctypes.c_size_t()
        while not stop.is_set():
            t = time.perf_counter()
            # WM_NULL, SMTO_ABORTIFHUNG omitted to measure slow old saves too.
            ok = U.SendMessageTimeoutW(ctypes.c_void_p(bae.window), 0, 0, 0, 0, 60000, ctypes.byref(result))
            latencies.append((time.perf_counter() - t, bool(ok), t))
            entered.set()
            time.sleep(.005)
    def watch_disk():
        while not stop.is_set():
            try:
                if file.stat().st_mtime_ns != before:
                    stamps["disk"] = time.perf_counter() - start
                    return
            except FileNotFoundError:
                pass
            time.sleep(.005)
    def records():
        def phase(elapsed):
            actions = ("drag_start","drag_sent","rename","typed","disk")
            return [k for k in actions if k in stamps and stamps[k] <= elapsed]
        for duration,ok,t in sorted(latencies, reverse=True)[:5]:
            print("Slowest probes",file.suffix,
                  "began(ms)",round((t-start)*1000,1),
                  "duration(ms)",round(duration*1000,1),
                  "after",phase(t-start), "received",ok,flush=True)
        print("Release drag and type (ms)", file.suffix, {k:round(v*1000,1) for k,v in stamps.items()},
              "WM_NULL max ms", round(max((v for v,_,_ in latencies), default=0)*1000,2),
              "samples",len(latencies),"timeout",any(not ok for _,ok,_ in latencies), flush=True)
    key(CTRL)
    time.sleep(.05)
    monitor = threading.Thread(target=probe, daemon=True)
    monitor.start()
    assert entered.wait(10)
    latencies.clear()
    start = time.perf_counter()
    key(ord("S"))
    key(ord("S"), True)
    key(CTRL, True)
    disk = threading.Thread(target=watch_disk, daemon=True)
    disk.start()
    try:
        time.sleep(.02)
        stamps["drag_start"]=time.perf_counter()-start
        d.hand.event(2)
        time.sleep(.035)
        for i in range(1, 13):
            d.hand.put(x + 4*i, y)
            time.sleep(.012)
        d.hand.event(4)
        stamps["drag_sent"] = time.perf_counter()-start
        time.sleep(.08)
        stamps["rename"]=time.perf_counter()-start
        press("Enter")
        time.sleep(.15)
        write("AfterDrag")
        time.sleep(.08)
        press("Enter")
        stamps["typed"] = time.perf_counter()-start
        time.sleep(.1)
        disk.join(90)
        time.sleep(.2)
    finally:
        stop.set()
        monitor.join(65)
        records()
    d.settle()
    bae.shot("dragged")
    state = d.script('var L = app.project.activeItem.layer(1); L.name + "|" + (L.startTime > 0) + "|" + L.startTime;')
    print("After input:", state[:240], title(bae), flush=True)
    assert "disk" in stamps and latencies and all(ok for _,ok,_ in latencies)
    assert "AfterDrag|true|" in state and "*" in title(bae), state[:240]


def measure(exe, out, file):
    out.mkdir(exist_ok=True, parents=True)
    bae, d = ready(exe, str(out), comp=False)
    try:
        choose(bae, file)
        assert until(lambda: len(bae.comps()) >= 51, 180, "51 compositions")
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
        drag_and_type(bae, d, file)
        assert {"disk", "title", "selection"} <= times.keys()
    finally:
        bae.process.kill()
        bae.process.wait(20)


if __name__ == "__main__":
    from own_folders import plug_in
    plugins = str(Path(sys.argv[2]).resolve() / "plugins")
    for n in range(1, 4):
        plug_in(f"BAE Probe {n}", (64*n, 32, 180), os.path.join(plugins, f"probe{n}.aex"))
    os.environ.update(BAE_AEX_PLUGIN_PATH=plugins, BAE_AEX_ONLY_PLUGIN_PATH="1")
    failed = []
    for suffix in ("bae", "aep"):
        try:
            measure(os.path.abspath(sys.argv[1]), Path(sys.argv[2]) / suffix,
                    Path(os.environ["FEEDBACK_DIR"]) / ("Scene." + suffix))
        except Exception:
            failed.append(suffix)
            traceback.print_exc()
    assert not failed, failed
