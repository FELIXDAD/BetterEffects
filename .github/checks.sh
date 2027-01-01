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
sudo apt-get update -q
sudo apt-get install -yq libasound2-dev libudev-dev pkg-config libwayland-dev libxkbcommon-dev libfontconfig1-dev libfreetype-dev
bash .github/linux.sh
run_check picker cargo test --locked -p bae-aex --lib replacing_a_tracker_preserves_an_open_options_snapshot
grep -F '1 passed; 0 failed;' results/picker.txt
cargo clippy --locked -p bae-aex -p bae-ui-motion --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl"
python3 .github/touched.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.txt
