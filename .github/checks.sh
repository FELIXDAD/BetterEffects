#!/bin/bash
set -euo pipefail
export XDG_RUNTIME_DIR="$RUNNER_TEMP/desktop"
mkdir -p "$XDG_RUNTIME_DIR" results
chmod 700 "$XDG_RUNTIME_DIR"
R=crates/bae-aex-runner
run_check() {
  local name=$1
  shift
  "$@" > "results/$name.txt" 2>&1 || { tail -45 "results/$name.txt"; return 1; }
  tail -4 "results/$name.txt"
}
compile_probe() {
  run_check "build-$1" cargo build --locked -p bae-aex-runner --bin bae-aex-runner --example monitor_answers
}
measure_runner() {
  run_check "release-$1" cargo build --locked --release -p bae-aex-runner --bin bae-aex-runner
  echo "$1 $(wc -c < target/release/bae-aex-runner)" | tee -a results/bytes.txt
}
sudo apt-get update -q
sudo apt-get install -yq libasound2-dev libudev-dev pkg-config libwayland-dev libxkbcommon-dev libfontconfig1-dev libfreetype-dev 
bash .github/linux.sh
red() {
  local name=$1
  shift
  if run_check "old-$name" "$@"; then exit 1; fi
  grep -F '0 passed; 1 failed;' "results/old-$name.txt"
}
green() {
  local name=$1
  shift
  run_check "$name" "$@" || return 1
  grep -E '[1-9][0-9]* passed; 0 failed;' "results/$name.txt"
}
lint=0
cp "$R/src/aegp/render.rs" "$RUNNER_TEMP/$(basename "$R/src/aegp/render.rs")"
sed -i 's/Some(pixels) if o.downsample !=/Some(pixels) if false \&\& o.downsample !=/' "$R/src/aegp/render.rs"
cp "$R/src/aegp/pictures.rs" "$RUNNER_TEMP/$(basename "$R/src/aegp/pictures.rs")"
sed -i 's/let skip = match field as i64/let skip = match 0i64/' "$R/src/aegp/pictures.rs"
fields=(cargo test --locked -p bae-aex-runner --lib requested_fields_keep_their_phase_when_the_region_moves)
resize=(cargo test --locked -p bae-aex-runner --lib layer_checkout_resamples_the_requested_grid_with_signed_origin)
red fields "${fields[@]}" || lint=1
red resize "${resize[@]}" || lint=1
cp "$RUNNER_TEMP/$(basename "$R/src/aegp/render.rs")" "$R/src/aegp/render.rs"
cp "$RUNNER_TEMP/$(basename "$R/src/aegp/pictures.rs")" "$R/src/aegp/pictures.rs"
green fields "${fields[@]}" || lint=1
green resize "${resize[@]}" || lint=1
green unchanged cargo test --locked -p bae-aex-runner --lib layer_renders_are_noted_then_given || lint=1
cargo clippy --locked -p bae-aex-runner --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" || lint=1
python3 .github/touched.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.txt || lint=1
measure_runner layerframe
git apply -R .github/layerframe.patch
measure_runner renderfield
git apply -R .github/renderfield.patch
measure_runner old
exit "$lint"
