"""Check both executables in one working tree, on the same disposable CI desktop."""
from pathlib import Path
import hashlib, json, os, shutil, subprocess as sp, sys, time
step, commit = sys.argv[1:]
assert os.environ.get("GITHUB_ACTIONS")=="true" and sys.platform=="win32"
sp.run(["git","switch","--detach",commit],check=True)
assert sp.check_output(["git","rev-parse","HEAD"],text=True).strip()==commit
assert not sp.check_output(["git","diff","--name-only","HEAD"])
os.environ["BAE_BUILD_SHA"]=commit
dest=Path("dist")/step
dest.mkdir(parents=True,exist_ok=True)
report=Path("results")/(step+".json")
start=time.monotonic()
run=sp.run(["cargo","xtask","size","--no-breakdown","--json",report])
meta=json.loads(report.read_text(encoding="utf-8"))
if run.returncode and meta["within_budget"]:
    run.check_returncode()
exe=Path(meta["binary"])
assert len(exe.read_bytes())==meta["bytes"] and commit.encode() in exe.read_bytes()
data={"commit":commit,"wall":round(time.monotonic()-start,2)}
for src in [exe,exe.with_name("bae-aex-runner.exe")]:
    shutil.copy2(src,dest/src.name)
    data[src.name]=[src.stat().st_size,hashlib.sha256(src.read_bytes()).hexdigest()]
print(data,flush=True)
(dest/"source.json").write_text(json.dumps(data))
(Path("results")/(step+"-sizes.json")).write_text(json.dumps(data))
if step=="base":
    after=json.loads(Path("results/fixed-sizes.json").read_text())
    for name in ["bae.exe","bae-aex-runner.exe"]:
        print(name,after[name][0]-data[name][0],flush=True)
