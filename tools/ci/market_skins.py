"""Same-runner startup and shipped byte counts for the two market skin changes."""
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import statistics
import struct
import subprocess as sp
import sys
import threading
import time
import zlib

assert os.environ.get("GITHUB_ACTIONS") == "true"
root = Path(os.environ["RUNNER_TEMP"])
report = root / "skin-019"
report.mkdir(exist_ok=True)
os.environ["BAE_HOME"] = str(root / "tool-home")
apple = sys.platform == "darwin"


def git(*args):
    return sp.check_output(["git", *args], text=True).strip()


def build(tag, revision):
    git("switch", "--quiet", "--detach", revision)
    assert git("rev-parse", "HEAD") == revision
    os.environ["BAE_BUILD_SHA"] = revision
    if apple:
        assert platform.machine() == "arm64"
        os.environ["RUSTFLAGS"] = (f"--remap-path-prefix={Path.home()}/.cargo=/cargo "
                                   f"--remap-path-prefix={Path.cwd()}=/bae "
                                   f"--remap-path-prefix={Path.home()}=/home")
    measure = report / (tag + "-size.json")
    status = sp.run(["cargo", "xtask", "size", "--no-breakdown", "--json", measure])
    metadata = json.loads(measure.read_text(encoding="utf-8"))
    if status.returncode and metadata["within_budget"]:
        status.check_returncode()
    source = Path(metadata["binary"])
    assert metadata["profile"] == "release"
    assert source.stat().st_size == metadata["built_bytes"]
    assert revision.encode() in source.read_bytes()
    exe = root / ("bin-" + tag) / source.name
    exe.parent.mkdir()
    shutil.copy2(source, exe)
    if apple:
        sp.run(["codesign", "-f", "-s", "-", "--pagesize", "16384", exe], check=True)
        sp.run(["codesign", "--verify", "--strict", exe], check=True)
    data = exe.read_bytes()
    assert len(data) == metadata["bytes"]
    result = dict(tag=tag, commit=revision, size=len(data),
                  sha256=hashlib.sha256(data).hexdigest())
    print(result, flush=True)
    return exe, result


def chunk(kind, raw):
    return (struct.pack(">I", len(raw)) + kind + raw
            + struct.pack(">I", zlib.crc32(kind + raw)))


def background():
    width, height = 3840, 2160
    header = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    rows = (b"\0" + b"\x14\x24\x3a" * width) * height
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
            + chunk(b"IDAT", zlib.compress(rows, 1)) + chunk(b"IEND", b""))


def profile(home):
    return {**os.environ, "HOME": str(home / "user"), "BAE_HOME": str(home),
            "BAE_LANG": "en", "BAE_LEVEL": "high"}


def fixture(exe, count, png):
    template = root / f"installed-{count}"
    (template / "config").mkdir(parents=True)
    (template / "user/Documents").mkdir(parents=True)
    values = {"appearance.language": "en", "appearance.skin": "adobe",
              "agent.mcp_endpoint": False, "updates.check_automatically": False,
              "updates.install_automatically": False, "previews.cache_frames_when_idle": False,
              "memory_cpu.performance_level_asked": True, "startup_repair.enable_home_screen": False}
    prefs = {"kind": "bae-preferences", "version": 1, "data": values}
    (template / "config/preferences.json").write_text(json.dumps(prefs), encoding="utf-8")
    for index in range(count):
        package = root / f"fixture-{count}-{index}"
        (package / "skins").mkdir(parents=True)
        manifest = f"""schema_version = 1
[plugin]
id = "org.example.card{index}"
version = "1.0.0"
api = "1.1"
host = ">=0.2.18"
name = "Card {index}"
[[skin]]
id = "demo"
file = "skins/demo.toml"
name = "Demo {index}"
"""
        (package / "bae-plugin.toml").write_text(manifest, encoding="utf-8")
        (package / "skins/demo.toml").write_text(
            "skin_version = 2\n[colors]\npanel = '#14243a'\n[background]\nfile = 'background.png'\n",
            encoding="utf-8")
        (package / "skins/background.png").write_bytes(png)
        sp.run([exe, "plugin", "install", package], cwd=template, env=profile(template),
               check=True, timeout=60, stdout=sp.DEVNULL)
    assert len(list((template / "plugins").rglob("background.png"))) == count
    return template


def measure(exe, template, run):
    home = root / f"trial-{run}"
    shutil.copytree(template, home)
    env = profile(home)
    start = time.perf_counter_ns()
    proc = sp.Popen([exe, "--log", "info,bae_frame=debug"], cwd=home, env=env,
                    stdout=sp.PIPE, stderr=sp.STDOUT, stdin=sp.DEVNULL)
    timeout = threading.Timer(45, proc.terminate)
    timeout.start()
    first_line = None
    tail = []
    try:
        for line in proc.stdout:
            now = (time.perf_counter_ns() - start) / 1e6
            if first_line is None:
                first_line = now
            tail.append(line.decode("utf-8", "replace").strip())
            if b" bae_frame: " in line and b"ms=" in line:
                return dict(first_log=round(first_line, 3), present=round(now, 3))
        raise RuntimeError(f"No recorded frame. Exit {proc.poll()}, {tail[-10:]}")
    finally:
        timeout.cancel()
        if proc.poll() is None:
            proc.terminate()
        proc.wait(timeout=10)


def compare():
    revs = [git("rev-parse", rev) for rev in ["HEAD~7","HEAD~6","HEAD~5","HEAD~2","HEAD~1"]]
    binaries = {}
    sizes = {}
    for tag, sha in zip(["base","shared","deferred","packed","centered"], revs):
        binaries[tag], sizes[tag] = build(tag, sha)
        (report / "sizes.json").write_text(json.dumps(sizes, indent=2))
    for a,b in zip(list(sizes),list(sizes)[1:]):
        print(a,b,"change",sizes[b]["size"]-sizes[a]["size"])
    png = background()
    modes = {count: fixture(binaries["base"], count, png) for count in (0, 1, 5)}
    for stage in ("base", "packed"):
        measure(binaries[stage], modes[0], "warm-"+stage)
    results = []
    for pair, order in enumerate((("base", "packed"), ("packed", "base"), ("base", "packed"))):
        for count in ((0, 1, 5), (5, 0, 1), (1, 5, 0))[pair]:
            for tag in order:
                row = measure(binaries[tag], modes[count], f"{pair}-{count}-{tag}")
                row.update(stage=tag, count=count, pair=pair)
                print(row, flush=True)
                results.append(row)
                (report / "timing.json").write_text(json.dumps(results, indent=2))
    for count in modes:
        sample = {tag: [r["present"] for r in results if r["count"] == count and r["stage"] == tag]
                  for tag in ("base", "packed")}
        assert all(len(group) == 3 for group in sample.values())
        print("Installed", count, "median ms", {k: statistics.median(v) for k, v in sample.items()},
              "paired ms saved", statistics.median(a-b for a, b in zip(*sample.values())))


if __name__ == "__main__":
    compare()
