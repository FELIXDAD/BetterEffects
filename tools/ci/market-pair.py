"""Measure both Windows release executables, retain the exact pair for desktop checks."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess as sp
import sys
import time

assert os.environ.get("GITHUB_ACTIONS") == "true" and sys.platform == "win32"
temp = Path(os.environ["RUNNER_TEMP"])
report = temp / "market-reports"
report.mkdir(exist_ok=True)
def capture(*args):
    return sp.check_output(args, text=True).strip()

(report / "rustc.txt").write_text(capture("rustc", "-vV"))
step = sys.argv[1]
commit=(temp/(step+"-ref")).read_text().strip()
def measure():
    sp.run(["git","switch","--detach",commit], check=True)
    assert capture("git","rev-parse","HEAD")==commit
    assert not capture("git","diff","--name-only","HEAD")
    os.environ["BAE_BUILD_SHA"]=commit
    path = report / (step + ".json")
    t=time.monotonic()
    run=sp.run(["cargo","xtask","size","--no-breakdown","--json",path])
    meta=json.loads(path.read_text(encoding="utf-8"))
    if run.returncode and meta["within_budget"]:
        run.check_returncode()
    assert meta["target"]=="x86_64-pc-windows-msvc" and meta["profile"]=="release"
    exe=Path(meta["binary"])
    data=exe.read_bytes()
    assert len(data)==meta["built_bytes"]==meta["bytes"] and commit.encode() in data
    record=dict(commit=commit, size=len(data), sha256=hashlib.sha256(data).hexdigest(),
                build_seconds=round(time.monotonic()-t,2))
    print(step,record,flush=True)
    dest=temp / "market-pair" / step
    dest.mkdir(parents=True)
    shutil.copy2(exe,dest/exe.name)
    shutil.copy2(exe.with_name("bae-aex-runner.exe"), dest/"bae-aex-runner.exe")
    return record
current = measure()
receipt=report/"narrow-record.json"
if step!="base":
    (report/(step+"-record.json")).write_text(json.dumps(current,indent=2))
else:
    after=json.loads(receipt.read_text())
    result=dict(before=current,after=after,increase=after["size"]-current["size"])
    offset=json.loads((report/"offset-record.json").read_text())
    result.update(offset=offset, move=offset["size"]-current["size"],pick=after["size"]-offset["size"])
    print(result)
    (report/"difference.json").write_text(json.dumps(result,indent=2))
