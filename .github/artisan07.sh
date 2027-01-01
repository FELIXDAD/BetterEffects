#!/bin/bash
set -euo pipefail
export XDG_RUNTIME_DIR="$RUNNER_TEMP/desktop"
mkdir -p "$XDG_RUNTIME_DIR" results
chmod 700 "$XDG_RUNTIME_DIR"
export BAE_AEX_RUNNER="$PWD/target/debug/bae-aex-runner" BAE_GPU_BACKEND=vulkan
sudo apt-get update -q
sudo apt-get install -yq libasound2-dev libudev-dev pkg-config libwayland-dev libxkbcommon-dev libfontconfig1-dev libfreetype-dev fonts-liberation mesa-vulkan-drivers
R=crates/bae-aex-runner
packages=(-p bae-aex-runner -p bae-aex-host -p bae-aex -p bae-script -p bae-interop-ae -p bae-motion -p bae-app -p bae-model -p bae-ui-motion -p bae-render -p bae-anim)
failed=0
run_check() {
  local name=$1
  shift
  "$@" 2>&1 | tee "results/$name.txt"
}
tests() {
  local name=$1 expected=$2
  shift 2
  if ! run_check "$name" cargo test --locked "$@" --nocapture --test-threads=1 || ! grep -F "test result: ok. $expected passed;" "results/$name.txt"; then
    failed=1
  fi
}
packages=(-p bae-aex-runner -p bae-aex-host -p bae-aex -p bae-ui-motion -p bae-render)
run_check fmt cargo fmt "${packages[@]}" -- --check || failed=1
bash .github/linux.sh
if run_check fixtures cargo build --locked --keep-going -p bae-aex-runner --example artisan --bin bae-aex-runner; then
    tests process 1 -p bae-aex-runner --test artisan -- interactive_draws_controls_between_prepare_and_swap
else failed=1; fi
tests runner 2 -p bae-aex-runner --lib -- viewport_pairs_are_local_to_the_active_view window_query_data_stays_with_one_instance_and_context
cargo clippy --locked --keep-going "${packages[@]}" --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" || failed=1
python3 .github/lines.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.txt || failed=1
exit "$failed"
