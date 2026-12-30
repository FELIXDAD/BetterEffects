"""Playback probe adapted from SDK team one. New scan probe uses the real window and cache."""
import csv
import ctypes as C
from ctypes import wintypes as W
import json
import os
from pathlib import Path
import re
import shutil
import statistics
import subprocess
import sys
import time

import psutil

root = Path.cwd()
sys.path.insert(0, str(root / "tools/windows"))
from bae_window import Bae, U, click, press, start, until
from plugin_windows import Names

U.SendMessageTimeoutW.argtypes = [W.HWND, W.UINT, W.WPARAM, W.LPARAM, W.UINT, W.UINT, C.POINTER(C.c_size_t)]
U.SendMessageTimeoutW.restype = C.c_ssize_t

def bench(bin, plugin, width, height):
    cmd = [bin, "try", "--frames", f"{width}x{height}x16", plugin]
    p = subprocess.run(cmd, check=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, encoding="utf-8", errors="replace", timeout=100)
    frames = [float(t) for t in re.findall(r"timing: RENDER ([\d.]+) ms", p.stderr)]
    assert len(frames) == 16, (p.stdout, p.stderr[-1300:])
    return {"first_render_ms":frames[0], "next_render_median_ms":statistics.median(frames[1:]),"render_ms":frames}

def video_memory(proc, ids):
    text = proc.communicate(timeout=30)[0].splitlines()
    if not text or proc.returncode:
        return None
    data = list(csv.reader(text))
    columns = [i for i, counter in enumerate(data[0]) if any(f"pid_{pid}_" in counter.lower() for pid in ids)]
    if not columns:
        return None
    values = []
    for row in data[1:]:
        try:
            values.append(sum(float(row[i]) for i in columns))
        except (ValueError,IndexError):
            pass
    return max(values) if values else None

def playback(exe, folder, runner, width, height):
    os.environ.update(BAE_AEX_RUNNER=str(runner), HOME=str(folder / "account"))
    (folder / "account").mkdir(exist_ok=True,parents=True)
    bae = start(exe, str(folder))
    try:
        labels = Names(bae.window)
        new = labels.find("New project") or labels.find("新建项目")
        if new:
            click(*new[1])
            time.sleep(2)
        script = f'''var c = app.project.items.addComp("Playback", {width}, {height}, 1, 24, 30);
var l = c.layers.addSolid([0.85,0.2,0.1],"Input",{width},{height},1);
l.property("Rotation").setValueAtTime(0,0);
l.property("Rotation").setValueAtTime(24,240);
l.property("ADBE Effect Parade").addProperty("BAE Looks");
c.openInViewer(); "scene ready";'''
        reply = bae.tool("script_run", source=script)
        print(reply[:300],flush=True)
        assert "scene ready" in reply, reply[:300]
        def frames():
            return Path(bae.log.name).read_text(encoding="utf-8", errors="replace").count("timing: RENDER ")
        until(lambda: frames() > 0, 90, "first render")
        initial = frames()
        bae.front()
        parent = psutil.Process(bae.process.pid)
        ids = {parent.pid}
        peak = 0
        stalls = []
        timeout_count = 0
        perf = subprocess.Popen(["typeperf",r"\GPU Process Memory(*)\Dedicated Usage","-si","1","-sc","9"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,errors="replace")
        press(0x20)
        start_time = last = time.monotonic()
        while time.monotonic() - start_time < 10:
            now = time.monotonic()
            ok = U.SendMessageTimeoutW(bae.window,0,0,0,2,2000,None)
            stalls.append((time.monotonic()-now)*1000)
            timeout_count += not ok
            if now-last >= 0.1:
                last=now
                rss = 0
                for process in [parent,*parent.children(recursive=True)]:
                    try:
                        rss += process.memory_info().rss
                        ids.add(process.pid)
                    except (psutil.NoSuchProcess,psutil.AccessDenied):
                        pass
                peak=max(peak,rss)
            time.sleep(.015)
        press(0x20)
        drawn = frames()-initial
        bae.shot("playback")
        return {"playback_frames_logged":drawn, "wm_null_max_ms":round(max(stalls),2), "timeouts_over_2s":timeout_count, "peak_sampled_rss":peak, "peak_dedicated_bytes":video_memory(perf,ids)}
    finally:
        if bae.process.poll() is None:
            bae.process.kill()
        bae.process.wait(timeout=20)
        bae.log.close()


results = root / "results"
results.mkdir(exist_ok=True)
def bins(label):
    folder = root / "measured" / label
    return folder / "bae.exe", folder / "bae-aex-runner.exe"

def scan(label, build, seed, expect):
    exe, binary = bins(build)
    out = results / label
    home = out / "home"
    (home / "config").mkdir(parents=True, exist_ok=True)
    (home / "cache").mkdir(exist_ok=True)
    cache = home / "cache/aex-stays.json"
    if seed:
        shutil.copyfile(seed, cache)
    os.environ.update(BAE_AEX_PLUGIN_PATH=str(root/"many"), BAE_AEX_RUNNER=str(binary), HOME=str(home))
    begin = time.monotonic()
    bae = Bae(str(exe), str(out), home=str(home))
    try:
        shown = time.monotonic()
        parent = psutil.Process(bae.process.pid)
        pids = set()
        peak = 0
        complete = None
        while time.monotonic()-shown < 80:
            now = time.monotonic()
            children = []
            for child in parent.children():
                try:
                    if child.name().lower()=="bae-aex-runner.exe" and child.is_running():
                        children.append(child)
                except (psutil.NoSuchProcess, psutil.AccessDenied):
                    pass
            peak = max(peak,len(children))
            pids.update(p.pid for p in children)
            if cache.exists():
                try:
                    records = json.loads(cache.read_bytes())
                except (OSError,ValueError):
                    continue
                count = sum(x["stays"].get("Ok",{}).get("formats") is not None for x in records.values())
                if (len(records)==48 and count==expect
                        and (seed or not any("Err" in x["stays"] for x in records.values()))):
                    complete = now
                    if expect == 48 and label=="upgrade" and not children:
                        break
                    if now-shown > 4 and not children:
                        break
            time.sleep(.015)
        assert complete is not None, (label,cache.exists())
        assert len(records)==48 and all("Ok" in x["stays"] for x in records.values())
        if expect:
            assert all(x["stays"]["Ok"]["formats"][0]["extensions"]==["b3f"] for x in records.values())
        log = Path(bae.log.name).read_text(encoding="utf-8", errors="replace")
        result = dict(label=label, window_ms=round((shown-begin)*1000,2),
                      cache_ready_after_window_ms=round((complete-shown)*1000,2) if label=="upgrade" else None,
                      sampled_peak=peak, observed_pids=len(pids), starts=log.count("started in "), formats=expect)
        print(result,flush=True)
        (results/f"scan-{label}.json").write_text(json.dumps(result,indent=2))
        return cache
    finally:
        if bae.process.poll() is None:
            bae.process.kill()
        bae.process.wait(timeout=20)
        bae.log.close()

os.environ.update(BAE_AEX_ONLY_PLUGIN_PATH="1", BAE_AEX_TIMING="1")
if sys.argv[1]=="scan":
    first = scan("seed", "before", None, 0)
    old = json.loads(first.read_bytes())
    for item in old.values():
        item["runner"]=[0,0]
    seed = results / "initial.json"
    seed.write_text(json.dumps(old))
    scan("old", "before", seed, 0)
    after = scan("upgrade", "registry", seed, 48)
    scan("warm", "registry", after, 48)
    sys.exit(0)

plugins = root / "fixture"
plugins.mkdir(exist_ok=True)
plugin = plugins / "looks.aex"
shutil.copyfile(root/"target/release/examples/looks.dll", plugin)
os.environ.update(BAE_AEX_PLUGIN_PATH=str(plugins))
failed = False
for width,height in [(1920,1080),(3840,2160)]:
    variants = ["before","queue","registry"]
    for label in (variants if width==1920 else variants[::-1]):
        exe,binary = bins(label)
        name = f"{label}-{width}"
        record = {"label":name, "bytes":binary.stat().st_size,"app_bytes":exe.stat().st_size}
        try:
            record.update(bench(binary, plugin, width,height))
            record.update(playback(exe,results/name,binary,width,height))
            assert record["playback_frames_logged"]>0, "playback drew no new frame"
        except Exception as exc:
            failed=True
            record["error"]=str(exc)[:600]
        print(record,flush=True)
        (results/f"{name}.json").write_text(json.dumps(record,indent=2))
sys.exit(int(failed))
