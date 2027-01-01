"""Same-runner size and Mach-O sections for consecutive skin revisions."""
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess as sp
import sys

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
    for check, args in [("sections",["size","-m"]), ("commands",["otool","-l"]), ("build",["vtool","-show-build"])]:
        (report / f"{tag}-{check}.txt").write_bytes(sp.check_output([*args, exe]))
    return result


assert apple
revisions = [(tag,git("rev-parse",sha)) for tag,sha in [
    ("deferred","f419a276027"), ("glide","3d3a12ed3a6"), ("market","6b9fffddc80"), ("packed","70c510e1ae7")]]
for (_,before),(_,after) in zip(revisions,revisions[1:]):
    assert git("rev-parse",after+"^") == before
sizes = {}
for tag,sha in revisions:
    sizes[tag] = build(tag,sha)
    (report / "sizes.json").write_text(json.dumps(sizes, indent=2))
