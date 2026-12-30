"""Create a six-frame movie through the shipping CLI, then verify every decoded frame."""
import json
import os
from pathlib import Path
import subprocess
import sys
import no_card_styles as fixture

root = Path("evidence/cli").resolve()
root.mkdir(parents=True, exist_ok=True)
exe = str(Path(sys.argv[1]).resolve())
project = root / "demo.bae"
movie = root / "demo.mp4"
fixture.MAKE = """app.newProject();
var c = app.project.items.addComp("Demo", 320, 240, 1, 1, 25);
c.layers.addSolid([0.6,0.2,0.1], "Card", 320, 240, 1);
var square = c.layers.addSolid([0.8,0.9,0.6], "Square", 40, 40, 1);
square.position.setValueAtTime(0, [48,120]);
square.position.setValueAtTime(0.2, [272,120]);
app.project.save(new File(%s)); "saved";"""
print("Project", fixture.make(exe, str(root / "maker"), str(project)), flush=True)
assert project.exists()
args = [exe, "render", str(project), "--comp", "Demo", "--frames", "0-5", "--format", "hevc",
        "--bits", "8", "--bitrate", "2", "--bitrate-mode", "vbr", "-o", str(movie), "--json"]
print("CLI", args[1:], flush=True)
run = subprocess.run(args, env={**os.environ,"BAE_HOME":str(root / "home")}, capture_output=True,
                     text=True, encoding="utf-8", errors="replace", timeout=240)
print("CLI status", run.returncode, run.stdout[-1400:], run.stderr[-1200:], flush=True)
assert run.returncode == 0
assert movie.is_file() and movie.stat().st_size > 0
import av
with av.open(str(movie)) as data:
    v = data.streams.video[0]
    codec, width, height = v.codec_context.name, v.width, v.height
    frames = list(data.decode(v))
    result = dict(codec=codec, width=width, height=height, frames=len(frames),
                  pixel_format=frames[0].format.name, bytes=movie.stat().st_size)
    print("Independently decoded", result)
    (root / "readback.json").write_text(json.dumps(result), encoding="utf-8")
    assert codec == "hevc" and (width, height) == (320,240) and len(frames) == 6
    assert all(f.format.name in ("yuv420p","yuvj420p","nv12") and (f.width,f.height)==(320,240) for f in frames)
    assert bytes(frames[0].planes[0]) != bytes(frames[-1].planes[0])
