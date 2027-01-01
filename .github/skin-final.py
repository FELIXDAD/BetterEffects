import os
from pathlib import Path
import json
import subprocess as sp
import sys
import re
import struct
import math
from collections import defaultdict

out = Path("out-skin")
out.mkdir(exist_ok=True)
shots = out / "shots"
shots.mkdir(exist_ok=True)
data = out / "frames"
data.mkdir(exist_ok=True)
windows = os.name == "nt"
suffix = ".exe" if windows else ""
app = Path("target/debug") / ("bae" + suffix)
sha = os.environ["GITHUB_SHA"]
test = "ui_frame_times_on_a_600_layer_project"
def run(*command, **kwargs):
    return sp.run(command, check=True, **kwargs)

def patch(path, before, after):
    p=Path(path)
    text=p.read_text()
    assert text.count(before)==1,(path,before)
    p.write_text(text.replace(before,after))
def shot(name,size,demo=True,scale="1",mode="darkest",**extra):
    path = shots / (name + ".bmp")
    env=dict(os.environ, BAE_SMOKE_FIXED_TIME="1", BAE_GPU_VALIDATION="0", BAE_LANG="zh", BAE_SMOKE_SIZE=size, BAE_SMOKE_SCALE=scale, BAE_SMOKE_APPEARANCE=mode, BAE_SMOKE_SCREENSHOT=str(path), BAE_SMOKE_SKIN="adobe", **extra)
    if demo: env["BAE_SMOKE_DEMO"]="1"
    else: env["BAE_SMOKE_INVOKE"]=""
    print("Capture",name, flush=True)
    run(str(app),"--headless","--smoke-test","24" if name.startswith("welcome") else "12",env=env,timeout=140)
    w,h = [int(x) for x in size.split("x")]
    assert path.stat().st_size>=w*h*4
def captures(variant):
    for mode in ("darkest","dark","light"):
        for scale in ("1","1.5","2"):
            shot(f"{variant}-{mode}-{scale}","1600x900",True,scale,mode)
def build(label,n):
    run("git","checkout","--detach",f"{sha}^{n}")
    print("Head",label,sp.check_output(["git","rev-parse","HEAD"],text=True).strip(),flush=True)
    pass
    patch("apps/bae/src/document.rs", "            bae_platform::VERSION\n", '            "0.2.18"\n')
    run("cargo","build","--locked","-p","bae","--config",'profile.dev.package."*".opt-level=0',"--config","profile.dev.debug=false")
    run("git","restore","--worktree","--","apps/bae/src","crates/bae-ui/src/settings.rs","crates/bae-ui/src/settings/skins.rs")
def pixels():
    report = {}
    for previous in sorted(shots.glob("parent-*.bmp")):
        current = shots / previous.name.replace("parent","classic")
        a,b = previous.read_bytes(), current.read_bytes()
        assert a[:54] == b[:54] and len(a)==len(b) and struct.unpack_from("<I",a,10)[0]==54
        count, largest = 0, 0
        if a != b:
            for i in range(54,len(a),4):
                if a[i:i+4] != b[i:i+4]:
                    count += 1
                    largest = max(largest, *(abs(x-y) for x,y in zip(a[i:i+4],b[i:i+4])))
        report[previous.name] = (count, largest)
        print(previous.name, "pixels, maximum delta", report[previous.name])
    (shots/"differences.json").write_text(json.dumps(report,indent=2))
    assert len(report)==9 and all(item == (0,0) for item in report.values())


if __name__=="__main__":
    action,*args=sys.argv[1:]
    globals()[action](*args)
