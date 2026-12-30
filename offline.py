import os, re, subprocess, sys, json, zipfile
from pathlib import Path
import imageio_ffmpeg

def project(bae, path, movie, env):
    """A comp of the movie, as if it was dragged to New Composition."""
    source = """var f = app.project.importFile(new ImportOptions(new File(%s))); var c = app.project.items.addComp("Main", f.width, f.height, 1, f.duration, 30);
c.layers.add(f); app.project.save(new File(%s)); [f.width, f.height, f.duration, f.frameRate, f.hasAudio, f.footageMissing].join(" ");""" % (json.dumps(movie.replace("\\", "/")), json.dumps(path.replace("\\", "/")))
    ask = [{"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "uneven", "version": "1"}}},
           {"jsonrpc": "2.0", "method": "notifications/initialized"},
           {"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "script_run", "arguments": {"source": source}}}]
    agent = subprocess.Popen([bae, "mcp", path, "--create", "--permission", "any-layer"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=log, env=env)
    said = None
    for one in ask:
        agent.stdin.write(json.dumps(one).encode() + b"\n"); agent.stdin.flush()
        while one.get("id") and (line := agent.stdout.readline()):
            answer = json.loads(line)
            if answer.get("id") == one["id"]:
                said = answer
                break
    agent.stdin.close(); agent.wait(60)
    text = json.dumps(said)
    print("made:", text[:700], flush=True)
    return re.search(r'128 64 ([\d.]+) ([\d.]+) (true|false) (true|false)', text)



root=Path(os.environ["RUNNER_TEMP"])/"offline"
root.mkdir()
env=dict(os.environ, HOME=str(root), BAE_HOME=str(root/"app"), DYLD_PRINT_LIBRARIES="1")
bae=sys.argv[1]
movie=str(root/"chart.mkv")
ffmpeg=imageio_ffmpeg.get_ffmpeg_exe()
subprocess.run([ffmpeg,"-v","error","-f","lavfi","-i","testsrc2=s=128x64:r=30","-frames:v","6","-c:v","libx264","-pix_fmt","yuv420p",movie],check=True)
with (root/"before.log").open("w") as log:
    before=project(bae,str(root/"before.bae"),movie,env)
    print("before",before and before.group(0))
    assert not before or before.group(4)=="true"
base=root/"app"/"data"/"Decoders"
with zipfile.ZipFile("BAE-FFmpeg-arm64.zip") as f:
    f.extractall(base)
with (root/"after.log").open("w") as log:
    after=project(bae,str(root/"after.bae"),movie,env)
loaded=[s for s in (root/"after.log").read_text(errors="replace").splitlines() if "Decoders/ffmpeg/lib" in s]
print("loaded",loaded[:8])
print("after",after and after.group(0))
if not after:
    print((root/"after.log").read_text(errors="replace")[-1400:])
assert after and abs(float(after.group(1))-.2)<.01 and float(after.group(2))==30 and after.group(3,4)==("false","false")
assert all(any(name in line for line in loaded) for name in ["libavcodec.62","libavformat.62","libavutil.60","libswresample.6"])

# Import metadata alone does not prove that the loaded component delivers frames.
def rgb(path):
    return subprocess.check_output([ffmpeg,"-v","error","-nostdin","-i",path,"-fps_mode","passthrough","-pix_fmt","rgb24","-f","rawvideo","-"])
ref=rgb(movie)
size=128*64*3
assert len(ref)==size*6
for n in (0,3,5):
    out=str(root/f"frame-{n}.png")
    p=subprocess.run([bae,"render",str(root/"after.bae"),"--comp","Main","--frame",str(n),"-o",out],capture_output=True,env=env,timeout=90)
    if p.returncode:
        print(p.stderr.decode(errors="replace")[-1400:])
        raise RuntimeError("The installed app could not render the imported frame")
    frame=rgb(out)
    assert len(frame)==size
    diff=[abs(a-b) for a,b in zip(frame,ref[n*size:(n+1)*size])]
    print("Decoded frame",n,"RGB mean absolute error",round(sum(diff)/size,4),"max",max(diff))
    assert sum(diff)/size < 15
