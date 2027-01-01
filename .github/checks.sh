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
cp "$R/src/interrupt.rs" "$RUNNER_TEMP/before-0"
sed -i 's/return crate::aegp::dialogs::abort();/return 0;/' "$R/src/interrupt.rs"
cp crates/bae-aex-host/src/windows.rs "$RUNNER_TEMP/before-1"
sed -i '/Progress::Poll(key) => {/,/Progress::End(key)/s/\&\& w.cancelled/\&\& false/' crates/bae-aex-host/src/windows.rs
cp "$R/src/host/events.rs" "$RUNNER_TEMP/before-2"
sed -i 's/Cache::for_draw(old, revision, when)/Cache::for_draw(None, revision, when)/' "$R/src/host/events.rs"
cp crates/bae-ui-motion/src/effects/plugin_ui.rs "$RUNNER_TEMP/before-3"
sed -i 's/|| answer.handled/|| false/' crates/bae-ui-motion/src/effects/plugin_ui.rs
abort=(cargo test --locked -p bae-aex-runner --lib abort_sees_progress_cancellation_until_the_top_dialog_closes)
top=(cargo test --locked -p bae-aex-host --lib cancelling_the_last_job_leaves_the_previous_and_the_next_alone)
reuse=(cargo test --locked -p bae-aex-runner --lib only_a_control_requesting_async_frames_gets_a_second_draw)
click=(cargo test --locked -p bae-ui-motion --lib only_a_declined_handle_press_reaches_the_selection_tool_once)
red abort "${abort[@]}" || lint=1
red top "${top[@]}" || lint=1
red reuse "${reuse[@]}" || lint=1
red click "${click[@]}" || lint=1
cp "$RUNNER_TEMP/before-0" "$R/src/interrupt.rs"
cp "$RUNNER_TEMP/before-1" crates/bae-aex-host/src/windows.rs
cp "$RUNNER_TEMP/before-2" "$R/src/host/events.rs"
cp "$RUNNER_TEMP/before-3" crates/bae-ui-motion/src/effects/plugin_ui.rs
green abort "${abort[@]}" || lint=1
green top "${top[@]}" || lint=1
green reuse "${reuse[@]}" || lint=1
green click "${click[@]}" || lint=1
green press cargo test --locked -p bae-aex-runner --lib a_plugin_gets_keys_and_idle_time || lint=1
green drag cargo test --locked -p bae-ui-motion --lib drags_go_only_to_who_follows_them || lint=1
cargo clippy --locked -p bae-aex-runner -p bae-aex-host -p bae-ui-motion --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" || lint=1
python3 .github/touched.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.txt || lint=1
measure_runner hit
git apply -R .github/hit.patch
measure_runner drawcache
git apply -R .github/drawcache.patch
measure_runner poll
git apply -R .github/poll.patch
measure_runner old
exit "$lint"
