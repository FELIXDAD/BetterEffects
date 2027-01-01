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
cp "$R/examples/arbitrary_answers.rs" "$RUNNER_TEMP/before-0"
sed -i 's/let bytes = bytes.strip_suffix(.*;/let bytes = bytes;/' "$R/examples/arbitrary_answers.rs"
cp crates/bae-ui-motion/src/effects/plugin_ui.rs "$RUNNER_TEMP/before-1"
sed -i 's/if side == 1 {/if side >= 1 {/' crates/bae-ui-motion/src/effects/plugin_ui.rs
raw=(cargo test --locked -p bae-aex-runner --example arbitrary_answers clipboard_field_is_bounded_by_the_supplied_length)
area=(cargo test --locked -p bae-ui-motion --lib screen_area_averages_physical_pixels_and_clips_at_the_window)
red raw "${raw[@]}" || lint=1
red area "${area[@]}" || lint=1
cp "$RUNNER_TEMP/before-0" "$R/examples/arbitrary_answers.rs"
cp "$RUNNER_TEMP/before-1" crates/bae-ui-motion/src/effects/plugin_ui.rs
green raw "${raw[@]}" || lint=1
green area "${area[@]}" || lint=1
green one cargo test --locked -p bae-aex-runner --lib a_control_samples_a_pixel_at_its_global_position || lint=1
green panel cargo test --locked -p bae-aex --lib only_the_asking_panel_can_supply_a_window_pixel || lint=1
green save cargo test --locked -p bae-aex-runner --lib save_uses_the_current_project_and_reports_the_host_error || lint=1
green film cargo test --locked -p bae-aex-runner --lib camera_suite_sets_millimeters_and_reads_the_current_project || lint=1
run_check example cargo build --locked -p bae-aex-runner --example arbitrary_answers || lint=1
cargo clippy --locked -p bae-aex-runner -p bae-motion -p bae-script -p bae-model -p bae-aex-host -p bae-aex -p bae-ui-motion --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" || lint=1
python3 .github/touched.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.txt || lint=1
measure_runner eyedropper
git apply -R .github/eyedropper.patch
git apply -R .github/refresh.patch
measure_runner film
git apply -R .github/film.patch
measure_runner save
git apply -R .github/save.patch
measure_runner old
exit "$lint"
