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
sudo apt-get install -yq libasound2-dev libudev-dev pkg-config libwayland-dev libxkbcommon-dev libfontconfig1-dev libfreetype-dev mesa-vulkan-drivers 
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
cp crates/bae-anim/src/eval.rs "$RUNNER_TEMP/before-0"
sed -i 's/let additional_masks = mask.as_ref()/let additional_masks = mask.as_ref().filter(|_| false)/' crates/bae-anim/src/eval.rs
cp crates/bae-script/src/prelude.js "$RUNNER_TEMP/before-1"
sed -i 's/slot > next.length/slot > 0/' crates/bae-script/src/prelude.js
cp "$R/src/aegp/idle_effects.rs" "$RUNNER_TEMP/before-2"
sed -i 's/param: MASK_SLOT | slot,/param: MASK_SLOT,/' "$R/src/aegp/idle_effects.rs"
maskdraw=(cargo test --locked -p bae-render --test masks effect_references_combine_in_parade_order_without_cutting_the_layer -- --nocapture)
maskedit=(cargo test --locked -p bae-script --test scripts effect_mask_references_append_replace_and_close_gaps)
maskstream=(cargo test --locked -p bae-aex-runner --lib effect_mask_streams_address_the_second_reference_after_replacement)
red maskdraw "${maskdraw[@]}" || lint=1
red maskedit "${maskedit[@]}" || lint=1
red maskstream "${maskstream[@]}" || lint=1
cp "$RUNNER_TEMP/before-0" crates/bae-anim/src/eval.rs
cp "$RUNNER_TEMP/before-1" crates/bae-script/src/prelude.js
cp "$RUNNER_TEMP/before-2" "$R/src/aegp/idle_effects.rs"
green maskdraw "${maskdraw[@]}" || lint=1
green maskedit "${maskedit[@]}" || lint=1
green maskstream "${maskstream[@]}" || lint=1
green single cargo test --locked -p bae-script --test scripts effects_have_their_compositing_options_last || lint=1
green existing cargo test --locked -p bae-render --test masks masks_that_do_not_mask_stay_for_effects_to_draw_along || lint=1
cargo clippy --locked -p bae-aex-runner -p bae-model -p bae-anim -p bae-motion -p bae-render -p bae-script -p bae-ui-motion --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" || lint=1
python3 .github/touched.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.txt || lint=1
measure_runner maskstream
git apply -R .github/maskstream.patch
measure_runner maskedit
git apply -R .github/maskedit.patch
measure_runner maskdraw
git apply -R .github/maskdraw.patch
measure_runner old
exit "$lint"
