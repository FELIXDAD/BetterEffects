#!/bin/bash
set -euo pipefail
export XDG_RUNTIME_DIR="$RUNNER_TEMP/desktop"
mkdir -p "$XDG_RUNTIME_DIR" results
chmod 700 "$XDG_RUNTIME_DIR"
R=crates/bae-aex-runner
run_check() {
  local name=$1
  shift
  "$@" 2>&1 | tee "results/$name.txt"
}
compile_probe() {
  run_check "build-$1" cargo build --locked -p bae-aex-runner --bin bae-aex-runner --example tracker_answers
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
session=(cargo test --locked -p bae-aex-runner --test stays a_registered_point_tracker_does_not_need_an_idle_loop -- --nocapture)
frame=(cargo test --locked -p bae-aex-runner --test stays point_tracking_uses_the_selected_world_and_keeps_context_between_frames -- --nocapture)
git apply -R .github/reg.patch
git apply -R .github/crop.patch
compile_probe red
red session "${session[@]}"
git apply .github/reg.patch
red frame "${frame[@]}"
git apply .github/crop.patch
run_check session "${session[@]}"
run_check frame "${frame[@]}"
run_check null cargo test --locked -p bae-aex-runner --lib an_absent_tracker_table_is_a_parameter_error
run_check suites cargo test --locked -p bae-aex-runner --lib interface::list -- --ignored --nocapture
python3 "$R/gen/interface.py" ~/.cargo/registry/src/*/after-effects-sys-0.4.0 results/suites.txt
python3 "$R/gen/table.py" > results/table.txt
grep -E 'AEGP_.*(Tracker|TrackData|Feature|FrameWorld|Cancelled|InstanceData|GlobalData|Accuracy)' docs/reference/ae/plugin-interface.tsv >results/tracker.tsv
lint=0
cargo clippy --locked -p bae-aex-runner -p bae-aex-host -p bae-aex --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" || lint=1
python3 .github/touched.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.txt || lint=1
git apply -R .github/worlds.patch
git apply -R .github/session.patch
measure_runner old
git apply .github/session.patch
measure_runner session
git apply .github/worlds.patch
measure_runner worlds
exit "$lint"
