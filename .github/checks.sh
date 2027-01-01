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
cp crates/bae-ui-motion/src/script_services/frame_jobs.rs "$RUNNER_TEMP/before-0"
sed -i 's/jobs.len() >= 2/jobs.len() >= 3/' crates/bae-ui-motion/src/script_services/frame_jobs.rs
cp "$R/src/aegp/later.rs" "$RUNNER_TEMP/before-1"
sed -i 's/queue.pending.push_back(request);/drop(request);/' "$R/src/aegp/later.rs"
jobs=(cargo test --locked -p bae-ui-motion --lib layer_requests_are_bounded_cancellable_and_collected_once)
pickup=(cargo test --locked -p bae-aex-runner --lib resident_checkouts_keep_polling_without_reissuing_a_pending_frame)
red jobs "${jobs[@]}" || lint=1
red pickup "${pickup[@]}" || lint=1
cp "$RUNNER_TEMP/before-0" crates/bae-ui-motion/src/script_services/frame_jobs.rs
cp "$RUNNER_TEMP/before-1" "$R/src/aegp/later.rs"
green jobs "${jobs[@]}" || lint=1
green pickup "${pickup[@]}" || lint=1
green crop cargo test --locked -p bae-aex-runner --lib a_part_of_a_frame_is_cut_out || lint=1
cargo clippy --locked -p bae-aex-runner -p bae-ui-motion -p bae-script --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" || lint=1
python3 .github/touched.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.txt || lint=1
measure_runner framepoll
git apply -R .github/framepoll.patch
measure_runner old
exit "$lint"
