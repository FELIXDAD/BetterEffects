set -euo pipefail
name=$1
ref=$2
dest="$(cygpath -m "$RUNNER_TEMP")/report/$name"
mkdir -p "$dest"
git checkout -q --detach "$ref"
git rev-parse HEAD > "$dest/revision.txt"
df -h .
rm -f target/release/bae.exe bae.map
python -c 'from pathlib import Path
script = Path("apps/bae/build.rs")
data = script.read_bytes()
where = b"if target_os == \"windows\" && target_env == \"msvc\" {"
assert data.count(where)==1
script.write_bytes(data.replace(where, where + b"\n        println!(\"cargo:rustc-link-arg-bin=bae=/MAP:{}\", manifest.join(\"../../bae.map\").display());"))'
cargo xtask size --no-breakdown --json "$dest/size.json" 2>&1 | tee "$dest/build.log" || test -s "$dest/size.json"
cat "$dest/size.json"
git restore --worktree -- apps/bae/build.rs
mv bae.map "$dest/"
python -c 'from pathlib import Path
import json,shutil,sys,os
src=Path(json.loads(Path(sys.argv[1]).read_text())["binary"])
dst=Path(os.environ["RUNNER_TEMP"])/"programs"/sys.argv[2]
dst.mkdir(exist_ok=True,parents=True)
shutil.copy2(src,dst/src.name)
runner=src.with_name("bae-aex-runner.exe")
if runner.exists(): shutil.copy2(runner,dst/runner.name)' "$dest/size.json" "$name"
