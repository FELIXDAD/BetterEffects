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
