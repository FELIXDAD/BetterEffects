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

def build(label, n):
    run("git", "checkout", "--detach", f"{sha}^{n}")
    head = sp.check_output(["git","rev-parse","HEAD"],text=True).strip()
    print("Release", label, head, flush=True)
    headless = Path("apps/bae/src/headless.rs")
    if label == "full":
        source = headless.read_text()
        anchor = '            prefs.set(bae_prefs::keys::SKIN, skin.as_str());'
        assert source.count(anchor)==1
        headless.write_text(source.replace(anchor, "            let skin = if let Ok(height) = std::env::var(\"BAE_QA_ROW_HEIGHT\") {\n                assert_eq!(skin, \"bae\");\n                let height = height.parse::<i64>()?;\n                assert!(matches!(height, 17 | 32));\n                let id = bae_ui::skin::new_custom_id(&prefs);\n                let mut copy = bae_ui::skin::preset(\"bae\").unwrap().to_json();\n                assert_eq!(copy[\"timeline\"][\"row_height\"], 25);\n                copy[\"timeline\"][\"row_height\"] = height.into();\n                assert!(prefs.set_custom_skin(&id, copy));\n                let loaded = bae_ui::skin::Skin::from_json(&id, prefs.custom_skin(&id).unwrap()).unwrap();\n                assert_eq!(loaded.style().timeline.row_height, height as f32);\n                id\n            } else {\n                skin\n            };\n" + anchor))
    run("cargo","build","--locked","-p","bae","--config",'profile.dev.package."*".opt-level=0',"--config","profile.dev.debug=false")
    if label == "full":
        run("git", "restore", "--worktree", "--", str(headless))
    (out/(label+".ready")).write_text(head)

def smoke(name, skin, lang="en", **extra):
    path = shots / (name + ".bmp")
    env = dict(os.environ, BAE_SMOKE_DEMO="1", BAE_SMOKE_FIXED_TIME="1",
               BAE_GPU_VALIDATION="0", BAE_LANG=lang, BAE_SMOKE_SIZE=extra.pop("BAE_SMOKE_SIZE","1600x900"),
               BAE_SMOKE_SCREENSHOT=str(path), BAE_SMOKE_SKIN=skin, **extra)
    report = "3863" if name.startswith("parent-") else "full"
    assert (out/(report+".ready")).is_file()
    run(str(app), "--headless", "--smoke-test", ("90" if name=="cards-zh" else "12"), env=env, timeout=360)
    assert path.stat().st_size >= 1600*900*4

def captures(variant):
    for mode in ("darkest", "dark", "light"):
        for scale in ("1", "2"):
            smoke(f"{variant}-{mode}-{scale}", "adobe", BAE_SMOKE_APPEARANCE=mode, BAE_SMOKE_SCALE=scale)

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
    assert len(report)==6 and all(item == (0,0) for item in report.values())

def bench_build(label):
    import shutil
    report = "3863" if label=="parent" else "full"
    assert (out/(report+".ready")).is_file()
    cmd = ["cargo", "test", "--release", "--locked", "-p", "bae-shell", "--lib", "--no-run", "--message-format=json", test]
    with (out / (label + "-build.json")).open("w") as log:
        proc = sp.Popen(cmd, stdout=sp.PIPE, text=True, encoding="utf-8")
        paths = []
        for line in proc.stdout:
            log.write(line)
            rec = json.loads(line)
            if rec["reason"] == "compiler-message":
                print(rec["message"]["rendered"],flush=True)
            if rec.get("executable") and rec.get("profile",{}).get("test",False):
                paths.append(rec["executable"])
        assert proc.wait() == 0 and len(paths)==1, paths
    shutil.copy2(paths[0], out / (label + suffix))

def replay():
    groups = defaultdict(list)
    for index,name in enumerate(["classic","parent","bae"]):
        label = "parent" if name == "parent" else "full"
        skin = "bae" if name == "bae" else "adobe"
        path = data/f"{index}-{name}.log"
        env = dict(os.environ, BAE_GPU_VALIDATION="0", BAE_LANG="en", BAE_SMOKE_SKIN=skin)
        with path.open("wb") as log:
            result = sp.run([str(out/(label + suffix)),test,"--ignored","--nocapture"], stdout=log,stderr=sp.STDOUT,env=env,timeout=600)
        lines = path.read_text(encoding="utf-8", errors="replace")
        print(name, result.returncode, lines[-1300:],flush=True)
        if result.returncode:
            raise RuntimeError(f"{name} bench failed")
        found = re.findall(r"skin_frame_ns (\w+) (\[.*?\])",lines)
        assert len(found)==7, path
        for scene,values in found:
            groups[name,scene].extend(json.loads(values))
    results={}
    failures=[]
    for name in ("parent","classic","bae"):
        results[name]={}
        for scene in ("idle","scrub","scroll","click","project","effect_controls","properties"):
            values = sorted(groups[name,scene])
            stats = [values[math.floor((len(values)-1)*q+0.5)] for q in (0.50,0.99,1)]
            results[name][scene]=stats
            delta = [round(100*(v/b-1),3) for v,b in zip(stats, results["parent"][scene])]
            print(name,scene,len(values),stats,delta)
            if max(delta[:2]) > (3 if name=="bae" else 0):
                failures.append([name,scene,delta])
    (data/"report.json").write_text(json.dumps({"times":results,"above":failures},indent=2))
    assert not failures, failures

if __name__=="__main__":
    action,*args=sys.argv[1:]
    if action=="build":
        build(*args)
    if action=="demo":
        smoke("bae-zh", "bae", "zh", BAE_SMOKE_SIZE="1920x1080")
        smoke("rows-25", "bae", "zh", BAE_SMOKE_SIZE="1600x1200")
        for height in ("17","32"):
            smoke("rows-"+height, "bae", "zh", BAE_QA_ROW_HEIGHT=height, BAE_SMOKE_SIZE="1600x1200")
        smoke("cards-zh","bae","zh", BAE_SMOKE_INVOKE='app.settings{"page":"appearance"}')
    if action=="capture":
        captures(*args)
    if action=="bench_build":
        bench_build(*args)
    if action=="pixels":
        pixels()
    if action=="replay":
        replay()
