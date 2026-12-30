set -euo pipefail
name=$1
ref=$2
dest="$RUNNER_TEMP/sizes/$name"
if [[ "$RUNNER_OS" == Windows ]]; then dest=$(cygpath -m "$dest"); fi
mkdir -p "$dest"
git cat-file -e "$ref^{commit}" 2>/dev/null || git fetch --no-tags --depth=1 origin "$ref"
git checkout -q --detach "$ref"
git rev-parse HEAD > "$dest/revision.txt"
df -h .
rm -f target/release/bae target/release/bae.exe
cargo xtask size --no-breakdown --json "$dest/size.json" 2>&1 | tee "$dest/build.log" || test -s "$dest/size.json"
cat "$dest/size.json"

if [[ "$name" == base || "$name" == effects || "$name" == selected ]]; then
  compiler=python3
  if [[ "$RUNNER_OS" == Windows ]]; then compiler=python; fi
  "$compiler" -c 'from pathlib import Path
import json,shutil,sys,os
src=Path(json.loads(Path(sys.argv[1]).read_text())["binary"])
dst=Path(os.environ["RUNNER_TEMP"])/"for-startup"/sys.argv[2]
dst.mkdir(exist_ok=True,parents=True)
shutil.copy2(src,dst/src.name)' "$dest/size.json" "$name"
  if [[ "$RUNNER_OS" == macOS ]]; then
    codesign --force --sign - "$RUNNER_TEMP/for-startup/$name/bae"
  fi
  if [[ "$name" == selected ]]; then
    if [[ "$RUNNER_OS" == Windows ]]; then python -m pip install --quiet pillow || true; fi
    "$compiler" "$RUNNER_TEMP/first-frame.py" 2>&1 | tee "$dest/startup.log"
  fi
fi
