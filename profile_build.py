"""Produce a release binary and a companion benchmark in one Windows checkout."""
import json
import os
from pathlib import Path
import shutil
import subprocess as sp
import sys

name = sys.argv[1]
changes = {"base": 0, "ae": 1, "sync": 1, "host": 5, "params": 0}
root = Path(os.environ["RUNNER_TEMP"])
dest = root / "programs" / name
out = root / "profiles"
dest.mkdir(parents=True)
out.mkdir(exist_ok=True)
(out / "revision.txt").write_text(os.environ["GITHUB_SHA"] + "\n")
(out / "baseline.txt").write_text(os.environ["BAE_BUILD_SHA"] + "\n")

sp.run(["git", "restore", "--worktree", "--", "Cargo.toml"], check=True)
sp.run(["git", "diff", "--exit-code", "--", "crates", "apps", "Cargo.lock"], check=True)
sp.run([sys.executable, "profile_prepare.py", name], check=True)
if name == "params":
    # Only the last build instruments the command implementations.
    sp.run([sys.executable, "parameter_prepare.py", "release"], check=True)
diff = sp.check_output(["git", "diff", "--", "Cargo.toml"], text=True)
assert diff.count('+opt-level = "z"') == diff.count('-opt-level = "s"') == changes[name]
(out / f"{name}.diff").write_text(diff)
print(diff, flush=True)

release = Path("target/release")
probe = release / "examples/profile_probe.exe"
for f in [release / "bae.exe", probe]:
    f.unlink(missing_ok=True)
report = out / f"{name}.json"
log = out / f"{name}.log"
with log.open("wb") as file:
    build = sp.run(["cargo", "xtask", "size", "--no-breakdown", "--json", report],
                   stdout=file, stderr=sp.STDOUT)
lines = log.read_text(errors="replace").splitlines()
print("\n".join(lines[-30:]))
row = json.loads(report.read_text())
if build.returncode and (row["pass"] or row["bytes"] <= row["budget_bytes"]):
    build.check_returncode()
assert row["version"] == "0.2.15" and row["target"] == "x86_64-pc-windows-msvc"
assert row["artifact"] == "app" and row["profile"] == "release"
app = Path(row["binary"])
raw = app.read_bytes()
assert len(raw) == row["bytes"] == row["built_bytes"]
assert os.environ["BAE_BUILD_SHA"].encode() in raw
for binary in (app, app.with_name("bae-aex-runner.exe")):
    shutil.copyfile(binary, dest / binary.name)
base = json.loads((out / "base.json").read_text())["bytes"]
print(f"{name}: {len(raw)} bytes, saved {base-len(raw)} bytes", flush=True)
if name == "base" and base != 53350912:
    print("::warning::Baseline differs from the v0.2.15 package. Review before counting savings.")

# Reuse xtask's remapped paths. Only the example's final optimization is
# pinned to bae's level 2. In particular host must not switch LTO to z.
cfg = [s.split(" --config ", 1)[1] for s in lines
       if s.startswith("$ cargo build ") and " --config target.x86_64-pc-windows-msvc.rustflags=" in s]
flags = ["--config", cfg[0]] if cfg else []
sp.run(["cargo", "rustc", "--locked", "--release", *flags, "-p", "bae-host",
        "--features", "bae-sync/hub", "--example", "profile_probe", "--", "-Copt-level=2"], check=True)
shutil.copyfile(probe, dest / probe.name)
