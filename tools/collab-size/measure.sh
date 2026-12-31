set -euo pipefail
export BAE_BUILD_SHA=$(git rev-parse "$1")
out="$GITHUB_WORKSPACE/proof/$2"
if [ "$RUNNER_OS" = Windows ]; then out=$(cygpath -u "$out"); fi
mkdir -p "$out"
git switch --detach "$BAE_BUILD_SHA"
echo "$BAE_BUILD_SHA" > "$out/revision.txt"
if [ "$RUNNER_OS" = macOS ]; then
  test "$(uname -m)" = arm64
  export RUSTFLAGS="--remap-path-prefix=$HOME/.cargo=/cargo --remap-path-prefix=$PWD=/bae --remap-path-prefix=$HOME=/home"
  export RUSTC_WRAPPER="$RUNNER_TEMP/collect_map"
  limit=44040192
  rc=43789232
else
  export RUSTC_WRAPPER="$(cygpath -w "$RUNNER_TEMP/collect_map.exe")"
  limit=54525952
  rc=53702656
fi
cargo xtask size --no-breakdown --json "proof/$2/size.json" || test -s "$out/size.json"
bytes=$(jq -r .bytes "$out/size.json")
echo "$2 size $bytes delta $((bytes-rc)) available $((limit-bytes))" | tee -a "$GITHUB_STEP_SUMMARY"
bin=$(jq -r .binary "$out/size.json")
if [ "$RUNNER_OS" = Windows ]; then bin=$(cygpath -u "$bin"); fi
grep -aFq "$BAE_BUILD_SHA" "$bin"
if [ -s bae.map ]; then mv bae.map "$out/bae.map"; fi
if [ "$RUNNER_OS" = macOS ]; then
  otool -l "$bin" > "$out/sections.txt"
  python3 "$RUNNER_TEMP/mac_byline.py" "$bin.dSYM" "$out/byline.tsv" || echo 'Use linker map for attribution'
else
  cp "$(dirname "$bin")/bae.pdb" "$RUNNER_TEMP/bae.pdb"
  python3 "$RUNNER_TEMP/win_byline.py" "$RUNNER_TEMP" && mv "$RUNNER_TEMP/byline.tsv" "$out/" || echo 'Use linker map for attribution'
fi
