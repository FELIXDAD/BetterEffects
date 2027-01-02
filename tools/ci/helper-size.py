"""Build the standalone runner at four verified commits. Use xtask's remap settings."""
import hashlib, json, os, shutil, subprocess as sp, sys, time
from pathlib import Path
assert os.environ.get('GITHUB_ACTIONS')=='true' and sys.platform=='win32'
def git(*args):
    return sp.check_output(['git', *args],text=True).strip()
def run(*args):
    sp.run(args,check=True)
base,caps,defaults,fixed = sys.argv[1:]
assert all(len(sha)==40 for sha in [fixed,defaults,caps,base])
for first,last in [(base,caps),(caps,defaults),(defaults,fixed)]:
    change = git('diff','--name-only',first,last).splitlines()
    print(first,last,change,flush=True)
    assert change and all(f.startswith(("crates/bae-aex-runner/src/","crates/bae-aex-runner/tests/","crates/bae-aex-runner/gen/","crates/bae-aex-runner/examples/","docs/")) for f in change)
target = 'x86_64-pc-windows-msvc'
run("cargo","fetch","--locked","--target",target)
cargo_home = Path(os.environ.get("CARGO_HOME",Path.home()/'.cargo'))
flags = [f"'--remap-path-prefix={p}='" for p in (cargo_home/"registry/src").iterdir()]
assert flags
config = f"target.{target}.rustflags=[{','.join(flags)}]"
data={}
for step,commit in [('base',base),('caps',caps),('defaults',defaults),('fixed',fixed)]:
    run('git','switch','--detach',commit)
    assert git("rev-parse","HEAD")==commit and not git("diff","--name-only","HEAD")
    os.environ["BAE_BUILD_SHA"]=commit
    start=time.monotonic()
    run("cargo","build","--release","--locked","-p","bae-aex-runner","--bin","bae-aex-runner","--config",config)
    exe=Path("target/release/bae-aex-runner.exe")
    dest=Path("dist")/step
    dest.mkdir(parents=True,exist_ok=True)
    shutil.copy2(exe,dest/exe.name)
    data[step] = dict(commit=commit,seconds=round(time.monotonic()-start,2),size=exe.stat().st_size,sha256=hashlib.sha256(exe.read_bytes()).hexdigest())
    print(step,data[step],flush=True)
    (dest/"source.json").write_text(json.dumps(data[step]))
    Path("results/size-pair.json").write_text(json.dumps(data,indent=2))
for first,last in [('base','caps'),('caps','defaults'),('defaults','fixed'),('base','fixed')]:
    print(first,last,data[last]['size']-data[first]['size'],flush=True)
