"""Validate both release executables and the xtask report for one exact source revision."""
import hashlib, json, os, subprocess as sp, sys
from pathlib import Path

label, sha = sys.argv[1:]
assert sp.check_output(["git", "rev-parse", "HEAD"],text=True).strip() == sha
assert not sp.check_output(["git", "diff", "--name-only", "HEAD"])
assert sys.platform == "win32" and "RUSTFLAGS" not in os.environ
os.environ["BAE_BUILD_SHA"] = sha
out = Path(os.environ["RUNNER_TEMP"]) / "sizes" / label
out.mkdir(parents=True)
report = out / "xtask.json"
res = sp.run(["cargo","xtask","size","--no-breakdown","--json",report])
meta = json.loads(report.read_bytes())
assert meta["package"] == "bae" and meta["version"] == "0.2.19"
assert meta["profile"] == "release" and meta["target"] == "x86_64-pc-windows-msvc"
assert meta["enforced"] and meta["pass"] == meta["within_budget"] == (res.returncode == 0)
assert meta["headroom_bytes"] == meta["budget_bytes"] - meta["bytes"]
assert meta["within_budget"] == (meta["headroom_bytes"] >= 0)
exe = Path(meta["binary"])
details = {"sha":sha, "rustc":sp.check_output(["rustc","-vV"], text=True).strip()}
for binary in (exe,exe.with_name("bae-aex-runner.exe")):
    data = binary.read_bytes()
    assert data[:2] == b"MZ" and len(data) > 0
    if binary == exe:
        assert len(data) == meta["bytes"] == meta["built_bytes"] and sha.encode() in data
    details[binary.name] = {"size":len(data), "sha256":hashlib.sha256(data).hexdigest()}
print(label, details)
(out / "pair.json").write_text(json.dumps(details, indent=2))

if exe.with_suffix('.pdb').exists():
    if sp.run([sys.executable, Path(__file__).with_name('size019_symbols.py'),out,exe.with_suffix('.pdb')]).returncode:
        print("No matching symbol map")
    else:
        import gzip
        code=out/'pdb-code.tsv'
        with gzip.open(code.with_suffix('.tsv.gz'),'wb') as stream:stream.write(code.read_bytes())
        code.unlink()
