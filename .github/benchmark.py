"""Measure an unmodified headless app and a built-in scene with no external plug-ins."""
import hashlib
import json
import os
from pathlib import Path
import runpy
import statistics
import subprocess as sp
import time

root = Path(os.environ["RUNNER_TEMP"]) / "sdk018"
out = Path("results")
ext = ".exe" if os.name == "nt" else ""
project = root / "plain.bae"
def app(tag):
    return str(root / tag / ("bae" + ext))

def settings(tag):
    home = root / ("home-" + tag)
    home.mkdir(exist_ok=True)
    env = dict(os.environ, BAE_HOME=str(home))
    env.pop("BAE_AEX_RUNNER", None)
    return env

source = """
(function () {
    var c = app.project.items.addComp("plain", 640, 360, 1, 1, 30);
    c.layers.addSolid([.06, .12, .18], "Background", 640, 360, 1, 1);
    for (var i = 0; i < 10; ++i) {
        var l = c.layers.addSolid([.25+i*.06, .7, .8-i*.05], "Patch "+i, 56, 32, 1, 1);
        var p = l.property("ADBE Transform Group").property("ADBE Position");
        p.setValueAtTime(0, [48 + 48*i, 28 + i*30]);
        p.setValueAtTime(1, [580 - 49*i, 28 + i*30]);
    }
    return c.name;
})();
"""
runpy.run_path("tools/aex-perf/bench.py")["mcp_script"](app("base"), str(project), source, settings("make"))
def execute(tag, step, *args):
    start = time.perf_counter_ns()
    run = sp.run([app(tag), *args], env=settings(tag), capture_output=True, timeout=300)
    dt = (time.perf_counter_ns() - start) / 1e6
    (out / (step+".log")).write_bytes(run.stdout + b"\n" + run.stderr)
    run.check_returncode()
    return dt, run.stdout.decode("utf-8", errors="replace")

samples = []
for k, tags in enumerate([("base","batch"), ("batch","base"), ("base","batch")],1):
    for tag in tags:
        name = f"{k}-{tag}"
        directory = root / ("frames-" + name)
        directory.mkdir()
        opened, stdout = execute(tag, name+"-open", "--headless", str(project))
        assert "opened " in stdout and "prim(s)" in stdout, stdout[-300:]
        elapsed, stdout = execute(tag, name+"-render", "render", str(project), "--comp", "plain",
                                  "--frames", "all", "-o", str(directory / "f_####.tif"),
                                  "--format", "tiff", "--depth", "8", "--json")
        report = json.loads(stdout)
        frames = sorted(directory.glob("*.tif"))
        assert len(frames) == 30, len(frames)
        hashes = [hashlib.sha256(f.read_bytes()).hexdigest() for f in frames]
        assert len(set(hashes)) > 1, "The project did not animate"
        item = dict(tag=tag, round=k, open_ms=opened, render_ms=report["total_ms"],
                    render_wall_ms=elapsed, frame_count=len(frames), images=hashes)
        samples.append(item)
        (out / "samples.json").write_text(json.dumps(samples, indent=2))
        print(tag, k, opened, report["total_ms"], elapsed, flush=True)

summary = {}
for metric in ("open_ms","render_ms","render_wall_ms"):
    old, new = [statistics.median(s[metric] for s in samples if s["tag"] == tag)
                for tag in ("base","batch")]
    summary[metric] = dict(base=old, batch=new, delta=new-old, pct=100*(new/old-1))
summary["matching_files"] = all(s["images"] == samples[0]["images"] for s in samples)
print(json.dumps(summary, indent=2))
(out/"timings.json").write_text(json.dumps(summary, indent=2))
