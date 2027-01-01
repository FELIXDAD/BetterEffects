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
green aep cargo test --locked -p bae-interop-ae --test import third_party_tracker_bytes_round_trip_without_the_plugin_installed || lint=1
model=crates/bae-aex-host/src/model.rs
controls=crates/bae-ui-motion/src/effects/controls.rs
for f in "$model" "$controls" "$R/src/host.rs" "$R/src/sample.rs"; do cp "$f" "$RUNNER_TEMP/$(basename "$f")"; done
sed -i '/|| ui.ecw_separator/a\        || ui.radio_button' "$model"
sed -i 's/slider_info: slider_info(def),/slider_info: None,/' "$R/src/host.rs"
sed -i 's/t.powf(power) \*/t */' "$controls"
sed -i '/let Some(p) = (unsafe { params.as_ref() }) else {/{n;s/return crate::gaps::refused(.*);/return 0;/;}' "$R/src/sample.rs"
hints=(cargo test --locked -p bae-aex-host --lib premiere_ui_hints_do_not_change_ae_parameter_definitions)
controls_test=(cargo test --locked -p bae-ui-motion --lib slider_exponent_maps_both_directions_and_reversed_ranges)
display=(cargo test --locked -p bae-aex-runner --lib slider_display_survives_registration_and_wire_round_trip)
sample=(cargo test --locked -p bae-aex-runner --lib both_sampling_interfaces_finish_zero_edge_samples_before_returning)
for test in hints display sample controls_test; do
  declare -n call=$test
  red "$test" "${call[@]}" || lint=1
done
for f in "$model" "$controls" "$R/src/host.rs" "$R/src/sample.rs"; do cp "$RUNNER_TEMP/$(basename "$f")" "$f"; done
for test in hints display sample controls_test; do
  declare -n call=$test
  green "$test" "${call[@]}" || lint=1
done
run_check examiners cargo build --locked -p bae-aex-runner --example slider_answers --example sampling_answers || lint=1
cargo clippy --locked -p bae-interop-ae -p bae-aex-runner -p bae-aex-host -p bae-aex -p bae-ui-motion --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" || lint=1
python3 .github/touched.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.txt || lint=1
measure_runner sliders
git apply -R .github/sliders.patch
measure_runner sample
git apply -R .github/sample.patch
measure_runner old
exit "$lint"
