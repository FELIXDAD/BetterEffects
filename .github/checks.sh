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
cp crates/bae-aex-host/src/windows.rs "$RUNNER_TEMP/$(basename crates/bae-aex-host/src/windows.rs)"
sed -i 's/self.suffix.clear();/\/\/ No reset/;s/\*value = Some(rgba);/*value = None;/' crates/bae-aex-host/src/windows.rs
cp crates/bae-ui-motion/src/timeline/columns.rs "$RUNNER_TEMP/$(basename crates/bae-ui-motion/src/timeline/columns.rs)"
sed -i 's/columns.layer_names = next\[0\];/columns.layer_names = false;/' crates/bae-ui-motion/src/timeline/columns.rs
notices_test=(cargo test --locked -p bae-aex-host --lib info_messages_cross_the_wire_in_command_order)
swatches=(cargo test --locked -p bae-aex-host --lib palette_slots_coalesce_without_overwriting_other_colors)
columns=(cargo test --locked -p bae-ui-motion --lib plugin_column_changes_follow_comp_tabs_and_preserve_manual_edits)
red notices_test "${notices_test[@]}" || lint=1
red swatches "${swatches[@]}" || lint=1
red columns "${columns[@]}" || lint=1
cp "$RUNNER_TEMP/$(basename crates/bae-aex-host/src/windows.rs)" crates/bae-aex-host/src/windows.rs
cp "$RUNNER_TEMP/$(basename crates/bae-ui-motion/src/timeline/columns.rs)" crates/bae-ui-motion/src/timeline/columns.rs
green notices_test "${notices_test[@]}" || lint=1
green swatches "${swatches[@]}" || lint=1
green columns "${columns[@]}" || lint=1

cargo clippy --locked -p bae-aex-runner -p bae-aex-host -p bae-ui-motion --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" || lint=1
python3 .github/touched.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.txt || lint=1
measure_runner columns
git apply -R .github/columns.patch
measure_runner palette
git apply -R .github/palette.patch
measure_runner uihost
git apply -R .github/uihost.patch
measure_runner old
exit "$lint"
