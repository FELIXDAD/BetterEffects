"""Windows runner timing + the application's actual playback message loop."""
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
from bae_window import U, click, press, start, until
from plugin_windows import Names

U.SendMessageTimeoutW.argtypes = [W.HWND, W.UINT, W.WPARAM, W.LPARAM, W.UINT, W.UINT, C.POINTER(C.c_size_t)]
U.SendMessageTimeoutW.restype = C.c_ssize_t

def bench(bin, plugin, width, height):
    cmd = [bin, "try", "--frames", f"{width}x{height}x16", plugin]
    p = subprocess.run(cmd, check=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, encoding="utf-8", errors="replace", timeout=100)
    print(p.stdout[:400],p.stderr[-300:],flush=True)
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
    os.environ.update(BAE_AEX_RUNNER=str(runner), HOME=str(folder / "account"), BAE_HOME=str(folder / "account"))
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
l.property("ADBE Effect Parade").addProperty("BAE Window Answers");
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


out = root / "results"
plugins = root / "fixture"
plugins.mkdir(exist_ok=True)
plugin = plugins / "window_answers.aex"
from plugin_menus import K
shutil.copyfile(root/"target/debug/examples/window_answers.dll", plugin)
def text(s):
    data=bytes([len(s)])+s.encode()
    return data+bytes(-len(data)%4)
parts=[(b'kind',b'TKFe'),(b'name',text('Window Answers')),(b'catg',text('Test')),
       (b'8664',b'EffectMain\0\0'),(b'eVER',(1<<19).to_bytes(4,'little')),(b'eMNA',text('BAE Window Answers'))]
resource=b'\1\0'+bytes(4)+len(parts).to_bytes(4,'little')
for key,data in parts:
    resource+=b'MIB8'+key[::-1]+bytes(4)+len(data).to_bytes(4,'little')+data
update=K.BeginUpdateResourceW(str(plugin),False)
assert update and K.UpdateResourceW(update,'PIPL',16000,1033,resource,len(resource))
assert K.EndUpdateResourceW(update,False)

os.environ.update(BAE_AEX_ONLY_PLUGIN_PATH="1", BAE_AEX_PLUGIN_PATH=str(plugins), BAE_AEX_TIMING="1")
if "--install" in sys.argv:
    print(bench(root/"target/debug/bae-aex-runner.exe",plugin,80,40))
    sys.exit(0)
failed = False
for width,height in [(1920,1080),(3840,2160)]:
    for label in (["before","after"] if width==1920 else ["after","before"]):
        binary = root / "measured" / label / "bae-aex-runner.exe"
        name = f"{label}-{width}"
        record = {"label":name, "bytes":binary.stat().st_size}
        try:
            try:
                record.update(bench(binary, plugin, width,height))
            except Exception as e:
                record["bench_error"]=str(e)[:600]
                failed=True
            record.update(playback(binary.with_name("bae.exe"),out/name,binary,width,height))
            assert record["playback_frames_logged"]>0, "playback drew no new frame"
        except Exception as exc:
            failed=True
            record["error"]=str(exc)[:600]
        print(record,flush=True)
        (out/f"{name}.json").write_text(json.dumps(record,indent=2))
sys.exit(int(failed))
