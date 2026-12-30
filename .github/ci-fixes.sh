#!/bin/bash
# Apply and undo only temporary patches on this CI checkout.
set -euo pipefail
out=results
run() {
  local name=$1
  shift
  "$@" 2>&1 | tee "$out/$name.txt"
}
build() {
  run "build-$1" cargo build --locked -p bae-aex-runner --bin bae-aex-runner --example "$2"
}
red() {
  local name=$1 expected=$2
  if run "old-$name" cargo test --locked -p bae-aex-runner --test "$3" -- --nocapture; then
    echo "$name did not fail"
    exit 1
  fi
  grep -F 'test result: FAILED' "$out/old-$name.txt"
  grep -F "$expected" "$out/old-$name.txt"
}
if [[ "$RUNNER_OS" == Linux ]]; then
  sudo apt-get update -q
  sudo apt-get install -yq libasound2-dev libudev-dev pkg-config libwayland-dev libxkbcommon-dev libfontconfig1-dev libfreetype-dev fonts-liberation
  bash .github/ci-linux.sh
  # The test effect calls a longer table. In the baseline fixture give
  # the old, unchanged struct an explicit null neighbour for a bounded read.
  git apply .github/old-padding.patch
  build old-padding asks_for_more
  red padding 'PARAMS_SETUP failed (1)' extension_slots
  git apply -R .github/old-padding.patch
fi
git apply .github/padding.patch
build padding asks_for_more
run padding cargo test --locked -p bae-aex-runner --test extension_slots -- --nocapture
run all-tables cargo test --locked -p bae-aex-runner --lib -- all_host_tables_have_extension_slots suites_are_given_as_ae_gives_them a_traced_function_is_as_the_real_one --test-threads=1
grep -F 'all_host_tables_have_extension_slots ... ok' "$out/all-tables.txt"
git apply -R .github/padding.patch
cp .github/queue-probe.rs crates/bae-aex-runner/examples/queue_state.rs
cp .github/queue-test.rs crates/bae-aex-runner/tests/queue_state.rs
printf '\n[[example]]\nname = "queue_state"\ncrate-type = ["cdylib"]\n' >> crates/bae-aex-runner/Cargo.toml
if [[ "$RUNNER_OS" == Linux ]]; then
  build old-queue queue_state
  red queue $'AEGP_GetRenderQueueState\tSMART_PRE_RENDER\t6\t' queue_state
fi
git apply .github/queue.patch
build queue queue_state
run queue cargo test --locked -p bae-aex-runner --test queue_state -- --nocapture
run access cargo test --locked -p bae-aex-runner --lib frame_reads_queue_state_but_cannot_change_it -- --nocapture
grep -F '1 passed' "$out/access.txt"
rm crates/bae-aex-runner/{examples,tests}/queue_state.rs
git restore crates/bae-aex-runner/Cargo.toml
if [[ "$RUNNER_OS" == Linux ]]; then
  run with-queue cargo check --locked -p bae-ui-motion -p bae-aex -p bae-aex-host -p bae-aex-runner --lib
fi
git apply -R .github/queue.patch
