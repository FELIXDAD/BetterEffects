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
cp crates/bae-interop-ae/src/aep/write/effects.rs "$RUNNER_TEMP/before-0"
sed -i 's/for id in limits {/for id in limits.take(1) {/' crates/bae-interop-ae/src/aep/write/effects.rs
cp "$R/src/aegp/layers.rs" "$RUNNER_TEMP/before-1"
sed -i 's/f.per_char_3d,/false,/' "$R/src/aegp/layers.rs"
cp crates/bae-motion/src/layer.rs "$RUNNER_TEMP/before-2"
sed -i 's/if p.attr == "null_layer" {/if false {/' crates/bae-motion/src/layer.rs
parade=(cargo test --locked -p bae-interop-ae --test import effect_mask_parade_keeps_reference_order_across_aep_save)
char=(cargo test --locked -p bae-aex-runner --lib null_and_per_character_switches_reach_the_layer_and_return_in_its_flags)
null=(cargo test --locked -p bae-script --test scripts an_av_layer_can_be_a_null_and_recover_its_source)
red parade "${parade[@]}" || lint=1
red char "${char[@]}" || lint=1
red null "${null[@]}" || lint=1
cp "$RUNNER_TEMP/before-0" crates/bae-interop-ae/src/aep/write/effects.rs
cp "$RUNNER_TEMP/before-1" "$R/src/aegp/layers.rs"
cp "$RUNNER_TEMP/before-2" crates/bae-motion/src/layer.rs
green parade "${parade[@]}" || lint=1
green char "${char[@]}" || lint=1
green null "${null[@]}" || lint=1
green text cargo test --locked -p bae-script --test scripts a_text_animator_takes_each_rotation || lint=1
green scene cargo test --locked -p bae-aex-runner --lib resident_calls_request_the_current_stack_only_for_live_handles || lint=1
cargo clippy --locked -p bae-aex-runner -p bae-aex-host -p bae-aex -p bae-interop-ae -p bae-motion -p bae-render -p bae-script --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" || lint=1
python3 .github/touched.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.txt || lint=1
measure_runner layerflags
git apply -R .github/layerflags.patch
measure_runner maskaep
git apply -R .github/maskaep.patch
measure_runner old
git apply -R .github/lean.patch
measure_runner deep
exit "$lint"
