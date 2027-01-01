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
app = Path("target/release") / ("bae" + suffix)
sha = os.environ["GITHUB_SHA"]
test = "ui_frame_times_on_a_600_layer_project"
def run(*command, **kwargs):
    return sp.run(command, check=True, **kwargs)


def edit(path, before, after):
    p=Path(path)
    text=p.read_text()
    assert text.count(before)==1,(path,before)
    p.write_text(text.replace(before,after))

def prepare(label):
    src="apps/bae/src/acceptance/responsiveness.rs"
    skin="crates/bae-ui/src/skin.rs"
    metrics="crates/bae-ui/src/skin/metrics.rs"
    theme="crates/bae-ui/src/theme.rs"
    run("git","checkout","--detach",sha+("^1" if label=="full" else "~5"))
    if label=="parent":
        run("git","restore","--source="+sha+"^1","--worktree","--",src)
    else:
        edit(skin,'        let table = bae_prefs::skin::parse_table(text).map_err(SkinError::Syntax)?;', '''        let mut table = bae_prefs::skin::parse_table(text).map_err(SkinError::Syntax)?;
        if id == "bae-slate" && let Ok(name) = std::env::var("BAE_QA_FONT") {
            table.get_mut("font").unwrap().as_table_mut().unwrap().insert("family".to_owned(), toml::Value::String(name));
        }''')
        edit(metrics, 'fn fit_labels(ctx: &Context) {', '''static FONT_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub fn take_font_ns() -> u64 {FONT_NS.swap(0, std::sync::atomic::Ordering::Relaxed)}
fn fit_labels(ctx: &Context) {
    let start_fitting = std::time::Instant::now();''')
        edit(metrics,'    ctx.data_mut(|d| d.insert_temp(id, labels));','''    ctx.data_mut(|d| d.insert_temp(id, labels));
    FONT_NS.fetch_add(start_fitting.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);''')
        edit(theme,'pub use crate::skin::metrics::finish_skin;', 'pub use crate::skin::metrics::{finish_skin, take_font_ns};')
        edit(src, '    frames: Vec<Duration>,', '    frames: Vec<Duration>,\n    fit: Vec<u64>,')
        edit(src, '            frames: Vec::new(),', '            frames: Vec::new(),\n            fit: Vec::new(),')
        edit(src, '        h.input_mut().events.extend(events);', '        bae_ui::theme::take_font_ns();\n        h.input_mut().events.extend(events);')
        edit(src, '        self.cpu.push(thread_cpu() - c);','        self.cpu.push(thread_cpu() - c);\n        self.fit.push(bae_ui::theme::take_font_ns());')
        edit(src,'            println!("skin_frame_ns {} {ns:?}", self.name);','            println!("skin_frame_ns {} {ns:?}", self.name);\n            println!("skin_fit_ns {} {:?}", self.name,self.fit);')
    edit(src, '            println!("skin_frame_ns {} {ns:?}", self.name);','''            println!("skin_frame_ns {} {ns:?}", self.name);
            let ns: Vec<_> = self.cpu.iter().map(Duration::as_nanos).collect();
            println!("skin_cpu_ns {} {ns:?}", self.name);''')
    # Reuse the same inputs and read thread CPU on Linux as on macOS.
    parent = "apps/bae/src/acceptance/mod.rs"
    edit(parent,'#[cfg(any(target_os = "macos", windows))]\nmod responsiveness;', 'mod responsiveness;')
    path = Path(src)
    head,tail = path.read_text().split("fn ui_frame_times(count: usize) {")
    path.write_text(head.replace('target_os = "macos"', 'target_os = "linux"') + "fn ui_frame_times(count: usize) {" + tail)
    print("Head",label,sp.check_output(["git","rev-parse","HEAD"],text=True).strip(),flush=True)
    bench_build(label)
    run("git","restore","--worktree","--",src,parent,"crates/bae-ui/src")
def bench_build(label):
    import shutil
    cmd = ["cargo", "test", "--release", "--locked", "-p", "bae-shell", "--lib", "--no-run", "--message-format=json", test]
    for cfg in ["profile.release.lto=false","profile.release.codegen-units=16","profile.release.debug=false"]:
        cmd[2:2]=["--config",cfg]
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
    os.sched_setaffinity(0, {max(os.sched_getaffinity(0))})
    groups = defaultdict(list)
    errors = []
    scenes = ["idle","scrub","scroll","click","project","effect_controls","properties"]
    for index,name in enumerate(["parent","classic","bae","font","bae","classic","parent"]):
        label = "parent" if name == "parent" else "full"
        skin = "bae-slate" if name in ("bae","font") else "adobe"
        path = data/f"{index}-{name}.log"
        env = dict(os.environ, BAE_GPU_VALIDATION="0", BAE_LANG="en", BAE_SMOKE_SKIN=skin)
        if name=="font": env["BAE_QA_FONT"]="DejaVu Sans"
        with path.open("wb") as log:
            result = sp.run([str(out/(label + suffix)),test,"--ignored","--nocapture"], stdout=log,stderr=sp.STDOUT,env=env,timeout=200)
        lines = path.read_text(encoding="utf-8", errors="replace")
        print(name, result.returncode, lines[-1440:],flush=True)
        if result.returncode:
            raise RuntimeError(f"{name} bench failed")
        for counter in ["frame","cpu"] + ([] if label=="parent" else ["fit"]):
            found = re.findall("skin_"+counter+r"_ns (\w+) (\[.*?\])",lines)
            assert [x[0] for x in found]==scenes, path
            for scene,values in found:
                groups[counter,name,scene].extend(json.loads(values))
    def stats(x):
        values=sorted(x)
        return [values[math.floor((len(values)-1)*q+0.5)] for q in (0.50,0.99,1)]
    results={}
    failures=[]
    for counter in ("frame","cpu","fit"):
        for name in ("parent","classic","bae","font"):
            if counter=="fit" and name=="parent": continue
            dst=results.setdefault(counter,{}).setdefault(name,{})
            for scene in scenes:
                values=groups[counter,name,scene]
                dst[scene]=s=stats(values)
                if counter=="fit":
                    print("fit",name,scene,len(values),s)
                    if (name=="font" and (min(values)==0 or max(values)>=1000000)) or (name!="font" and max(values)):
                        failures.append([counter,name,scene,s])
                    continue
                delta = [round(100*(v/max(b,1)-1),3) for v,b in zip(s, results[counter]["parent"][scene])]
                print(counter,name,scene,len(values),s,delta)
                if counter=="frame" and name in ("classic","bae") and max(delta[:2]) > (3 if name=="bae" else 0):
                    failures.append([counter,name,scene,delta])
    (data/"report.json").write_text(json.dumps({"times":results,"above":failures},indent=2))
    assert not failures, failures
if __name__=="__main__":
    action,*args=sys.argv[1:]
    globals()[action](*args)
