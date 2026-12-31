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

def playback(exe, folder, runner, width, height, movie):
    os.environ.update(BAE_AEX_RUNNER=str(runner), HOME=str(folder / "account"))
    (folder / "account").mkdir(exist_ok=True,parents=True)
    begin = time.monotonic()
    bae = Bae(str(exe), str(folder))
    shown = 1000 * (time.monotonic() - begin)
    print(f"first visible window {folder.name} {shown:.2f} ms",flush=True)
    try:
        until(bae.endpoint,60,"control endpoint")
        time.sleep(6)
        bae.front()
        bae.shot("start")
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
        if movie:
            source = (root / "movie" / f"{width}.b3f").as_posix()
            script = script.replace('var l = c.layers.addSolid([0.85,0.2,0.1],"Input",'+str(width)+','+str(height)+',1);',
                'var item = app.project.importFile(new ImportOptions(new File(' + json.dumps(source) + '))); if (item.width != '+str(width)+' || item.height != '+str(height)+') throw Error("wrong size"); var l = c.layers.add(item);')
            assert "importFile" in script
            time.sleep(2)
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
        return {"first_window_ms":round(shown,2), "playback_frames_logged":drawn, "wm_null_max_ms":round(max(stalls),2), "timeouts_over_2s":timeout_count, "peak_sampled_rss":peak, "peak_dedicated_bytes":video_memory(perf,ids)}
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

if sys.argv[1] == "setup":
    example = root / "crates/bae-aex-runner/examples/aeio_reader.rs"
    src = example.read_text()
    for old,new in [
        ("info.max_width = 65;", "info.max_width = 3840;"),
        ("info.max_height = 33;", "info.max_height = 2160;"),
        ("set!(AEGP_SetInSpecDimensions, 65, 33);", "let (width, height) = if bytes[4] == 255 { (1920, 1080) } else { (3840, 2160) }; set!(AEGP_SetInSpecDimensions, width, height);"),
        ("value: 3,", "value: 720,"),
        ("if index >= 3 {", "if index >= 720 {"),
        ("[1 + index as usize]", "[1 + index as usize % 3]")]:
        assert src.count(old) == 1, old
        src = src.replace(old,new)
    example.write_text(src)
    (root/"crates/bae-aex-runner/tests/aeio_perf.rs").write_text(r'''mod install;
use bae_aex_host::ipc::{Runner, FileTime};
use install::{RUNNER, install};
use std::path::{Path, PathBuf};
use std::time::Instant;

#[test]
fn measure_mapping() {
    let dir = PathBuf::from(std::env::var_os("BAE_FIXTURE_DIR").unwrap());
    let plugin = install(&dir, "aeio_reader", true);
    let discovery = dir.parent().unwrap().join("discovery");
    std::fs::create_dir(&discovery).unwrap();
    std::fs::copy(&plugin,discovery.join("Three.aex")).unwrap();
    let writer = install::install_entry(&discovery, "aeio_reader", Some("WriterMain"));
    std::fs::rename(writer, discovery.join("Cells.aex")).unwrap();
    for (width, height, red) in [(1920,1080,255u8),(3840,2160,254)] {
        let path = dir.join(format!("{width}.b3f"));
        let colours = [[red,0,0,128],[0,255,0,64],[0,0,255,192]];
        let mut bytes = *b"BAE3............";
        bytes[4..].copy_from_slice(colours.as_flattened());
        std::fs::write(&path,bytes).unwrap();
        let launch = Instant::now();
        let mut runner = Runner::start_for(Path::new(RUNNER), &plugin).unwrap();
        let readers = runner.file_formats(&plugin).unwrap();
        let (id, info) = runner.open_file(&readers[0], &path).unwrap();
        let startup = launch.elapsed().as_secs_f64()*1000.;
        assert_eq!(info.size,[width,height]);
        let mut times = Vec::new();
        for index in 0..16 {
            let at = FileTime {start:(index,24), duration:(1024,24576)};
            let begin = Instant::now();
            let frame = runner.read_file_frame(id,info,at).unwrap();
            times.push(begin.elapsed().as_secs_f64()*1000.);
            let [r,g,b,a] = colours[index as usize % 3];
            assert_eq!(frame.len(),width as usize*height as usize*4);
            assert_eq!(frame[..4],[255,r,g,b]);
            assert_eq!(frame[frame.len()-4..],[a,r,g,b]);
        }
        let first = times[0];
        let mut later = times[1..].to_vec();
        later.sort_by(f64::total_cmp);
        let median = later[7];
        let out = dir.parent().unwrap().join(format!("results/aeio-{width}.json"));
        std::fs::write(out,format!(r#"{{"startup":{startup},"first":{first},"median":{median},"ms":{times:?}}}"#)).unwrap();
        runner.close_file(id).unwrap();
    }
    let sound_dir = dir.parent().unwrap().join("sound");
    std::fs::create_dir(&sound_dir).unwrap();
    let audio = install::install_entry(&sound_dir,"aeio_reader",Some("AudioMain"));
    let path = sound_dir.join("pulse.b3a");
    std::fs::write(&path,b"BAE3............").unwrap();
    let launch = Instant::now();
    let mut runner = Runner::start_for(Path::new(RUNNER), &audio).unwrap();
    let readers = runner.file_formats(&audio).unwrap();
    let (id, info) = runner.open_file(&readers[0], &path).unwrap();
    let startup = launch.elapsed().as_secs_f64()*1000.;
    assert!(info.stereo_pcm);
    let mut times = Vec::new();
    for _ in 0..16 {
        let begin = Instant::now();
        let data = runner.read_file_sound(id,0,6000).unwrap();
        times.push(begin.elapsed().as_secs_f64()*1000.);
        assert_eq!(data.len(),24000);
        assert_eq!(&data[23998..],&12288i16.to_ne_bytes());
    }
    let first = times[0];
    let mut later = times[1..].to_vec();
    later.sort_by(f64::total_cmp);
    let median = later[7];
    let out = dir.parent().unwrap().join("results/pcm-read.json");
    std::fs::write(out,format!(r#"{{"startup":{startup},"first":{first},"median":{median},"ms":{times:?}}}"#)).unwrap();
    runner.close_file(id).unwrap();
}''')
    sys.exit(0)

os.environ.update(BAE_AEX_ONLY_PLUGIN_PATH="1", BAE_AEX_TIMING="1")
# Each build sees the same two independent input/output descriptions on a fresh startup.
if sys.argv[1] == "startup":
    os.environ.update(BAE_AEX_PLUGIN_PATH=str(root/"discovery"))
    for label in ["before","reader","writers"]:
        exe, binary = bins(label)
        home = results / ("startup-" + label)
        home.mkdir()
        os.environ.update(BAE_AEX_RUNNER=str(binary), BAE_EXAMINER=str(home), HOME=str(home/"user"))
        (home/"user").mkdir()
        begin = time.monotonic()
        bae = Bae(str(exe), str(home))
        try:
            window = (time.monotonic()-begin)*1000
            log = home/"answers.tsv"
            until(lambda: log.exists() and all(item in log.read_text(encoding="utf-8",errors="replace") for item in ["B3fr", "B3ow"]), 45, "both entry points")
            opened = (time.monotonic()-begin)*1000
            data = {"window_ms":round(window,2),"both_registered_ms":round(opened,2)}
            print("Startup",label,data,flush=True)
            (results/("startup-"+label+".json")).write_text(json.dumps(data))
        finally:
            if bae.process.poll() is None:
                bae.process.kill()
            bae.process.wait(timeout=20)
            bae.log.close()
    sys.exit(0)
plugins = root / "fixture"
plugins.mkdir(exist_ok=True)
plugin = plugins / "looks.aex"
shutil.copyfile(root/"target/release/examples/looks.dll", plugin)
os.environ.update(BAE_AEX_PLUGIN_PATH=str(plugins))
shutil.copyfile(plugin, root / "movie/looks.aex")
failed = False
for width,height in [(1920,1080),(3840,2160)]:
    variants = ["before","reader","writers","movie"]
    for label in (variants if width==1920 else variants[::-1]):
        movie = label == "movie"
        os.environ.update(BAE_AEX_PLUGIN_PATH=str(root/"movie" if movie else plugins))
        exe,binary = bins("writers" if movie else label)
        name = f"{label}-{width}"
        record = {"label":name, "bytes":binary.stat().st_size,"app_bytes":exe.stat().st_size}
        try:
            if not movie:
                record.update(bench(binary, plugin, width,height))
            record.update(playback(exe,results/name,binary,width,height,movie))
            assert record["playback_frames_logged"]>0, "playback drew no new frame"
        except Exception as exc:
            failed=True
            record["error"]=str(exc)[:600]
        print(record,flush=True)
        (results/f"{name}.json").write_text(json.dumps(record,indent=2))
sys.exit(int(failed))
