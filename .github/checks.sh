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
sudo apt-get install -yq libasound2-dev libudev-dev pkg-config libwayland-dev libxkbcommon-dev libfontconfig1-dev libfreetype-dev pocl-opencl-icd ocl-icd-libopencl1 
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
export BAE_TEST_OPENCL_CPU=1 POCL_MAX_PTHREAD_COUNT=2
events="$R/src/host/events.rs"
ui=crates/bae-ui-motion/src
for f in "$R/src/host.rs" "$R/src/sample.rs" "$R/src/gpu.rs" "$events" "$ui/arbitrary_keys.rs" "$ui/effects/controls.rs" "$ui/effects/plugin_ui.rs"; do cp "$f" "$RUNNER_TEMP/$(basename "$f")"; done
sed -i 's/if event.frame ==/if false \&\& event.frame ==/;s/legacy_tool(TOOL.load(Ordering::Relaxed))/legacy_tool(1)/' "$events"
sed -i 's/if !frame.is_finite()/if frame < 0. || !frame.is_finite()/' "$ui/arbitrary_keys.rs"
sed -i 's/t.powf(power) \*/t */' "$ui/effects/controls.rs"
sed -i 's/Hand => 13,/Hand => 1,/' "$ui/effects/plugin_ui.rs"
sed -i 's/slider_info: slider_info(def),/slider_info: None,/' "$R/src/host.rs"
sed -i '/let Some(p) = (unsafe { params.as_ref() }) else {/{n;s/return crate::gaps::refused(.*);/return 0;/;}' "$R/src/sample.rs"
display=(cargo test --locked -p bae-aex-runner --lib slider_display_survives_registration_and_wire_round_trip)
sample=(cargo test --locked -p bae-aex-runner --lib both_sampling_interfaces_finish_zero_edge_samples_before_returning)
sed -i 's/current.or_else(|| offered(false).next())/current.or_else(usual)/' "$R/src/gpu.rs"
enum=(cargo test --locked -p bae-aex-runner --lib enumerate_opencl_before_gpu_device_setup -- --ignored)
tool=(cargo test --locked -p bae-aex-runner --lib tool_selection_is_observable_and_returned_only_once)
port=(cargo test --locked -p bae-aex-runner --lib only_a_port_without_a_view_uses_its_registered_dimensions)
toolbar=(cargo test --locked -p bae-ui-motion --lib registered_tool_ids_round_trip_through_the_toolbar)
curve=(cargo test --locked -p bae-ui-motion --lib slider_exponent_maps_both_directions_and_reversed_ranges)
clipboard=(cargo test --locked -p bae-ui-motion --lib arbitrary_key_text_keeps_tabs_subframes_and_multiple_columns)
for test in enum sample display tool port toolbar curve clipboard; do
  declare -n call=$test
  red "$test" "${call[@]}" || lint=1
done
for f in "$R/src/host.rs" "$R/src/sample.rs" "$R/src/gpu.rs" "$events" "$ui/arbitrary_keys.rs" "$ui/effects/controls.rs" "$ui/effects/plugin_ui.rs"; do cp "$RUNNER_TEMP/$(basename "$f")" "$f"; done
for test in enum sample display tool port toolbar curve clipboard; do
  declare -n call=$test
  green "$test" "${call[@]}" || lint=1
done
green copy cargo test --locked -p bae-aex-runner --lib opencl_world_is_writable_by_an_external_queue_client -- --ignored || lint=1
green version cargo test --locked -p bae-aex-runner --lib opencl_versions_match_the_ae_26_minimum || lint=1
run_check example cargo build --locked -p bae-aex-runner --example port_answers || lint=1
cargo clippy --locked -p bae-aex-runner -p bae-aex-host -p bae-aex -p bae-ui-motion --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" || lint=1
python3 .github/touched.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.txt || lint=1
measure_runner customui
git apply -R .github/customui.patch
measure_runner tools
git apply -R .github/tools.patch
measure_runner old
exit "$lint"
