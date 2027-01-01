"""Exercise the installed motion package with real MCP commands on the 60 Hz acceptance clock."""
import os
import subprocess as sp
import shutil
import sys
import tomllib
from pathlib import Path
import imageio_ffmpeg

assert os.environ["RUNNER_ENVIRONMENT"]=="github-hosted" and sys.platform=="darwin"
exe=Path("target/debug/bae").resolve(strict=True)
root=Path(os.environ["RUNNER_TEMP"])/"companions"
out=root/"evidence"
out.mkdir(parents=True)
home=root/"home"
(home/"user"/"Documents").mkdir(parents=True)
env={**os.environ,"BAE_HOME":str(home),"HOME":str(home/"user"),"BAE_LANG":"zh-CN","BAE_LEVEL":"high",
    "BAE_SMOKE_SKIN":"bae-slate","BAE_SMOKE_APPEARANCE":"dark","BAE_SMOKE_FIXED_TIME":"1",
    "BAE_SMOKE_SIZE":"1280x744","BAE_SMOKE_SCALE":"1.5","BAE_SMOKE_INVOKE":"smoke.noop"}
pack="org.bae.agent-companions"
sp.run([exe,"plugin","install",pack],cwd=root,env=env,check=True)
paths=[p for p in (home/"plugins").rglob("bae-plugin.toml")
       if tomllib.loads(p.read_text())["plugin"]["id"]==pack]
manifest=tomllib.loads(paths[0].read_text())
assert len(paths)==1 and manifest["plugin"]["version"]=="1.0.0" and "permissions" not in manifest
skin=tomllib.loads((paths[0].parent/manifest["skin"][0]["file"]).read_text())
print("Resolved market package",pack,manifest["plugin"]["version"],skin["motion"],flush=True)
assert len(skin["actor"])==3 and skin["motion"]["bounce"]==0
log=root/"render.log"
with log.open("wb") as stream:
    run=sp.run([exe,"--headless","--smoke-test","1068","--log","info"],cwd=root,env=env,
               stdout=stream,stderr=sp.STDOUT,timeout=1400)
lines=log.read_text(errors="replace").splitlines()
trace=[l for l in lines if l.startswith("TRACE019 ") or "performance level" in l]
(out/"trace.txt").write_text("\n".join(trace))
print("\n".join(l for l in trace if l.startswith("TRACE019 event") or "performance level" in l))
paths=sorted((home/"state").glob("frame-*.png"))
if paths:
    shutil.copyfile(paths[-1],out/"last.png")
if run.returncode!=0:
    print("\n".join(l[:400] for l in lines if not l.startswith("TRACE019 "))[-1700:])
    run.check_returncode()
assert len(paths)==1068 and sum(l.startswith("TRACE019 event") for l in trace)==18
for i in [51,463,811,913,951,999,1032]:
    shutil.copyfile(paths[i],out/paths[i].name)
sp.run([imageio_ffmpeg.get_ffmpeg_exe(),"-v","error","-nostdin","-framerate","60","-i",
    str(home/"state"/"frame-%04d.png"),"-an","-c:v","libx264rgb","-preset","veryfast",
    "-crf","0","-pix_fmt","rgb24","-movflags","+faststart",str(out/"Companions.mp4")],check=True)
print("Encoded",len(paths),"frames",(out/"Companions.mp4").stat().st_size,"B")
