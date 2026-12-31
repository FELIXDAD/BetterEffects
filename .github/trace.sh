#!/bin/bash
set -euo pipefail
export PYTHONUTF8=1
R=crates/bae-aex-runner
run() {
  local name=$1
  shift
  "$@" 2>&1 | tee "results/$name.txt"
}
build() {
  run "build-$1" cargo build --locked -p bae-aex-runner --bin bae-aex-runner --example examiner --example window_answers
}
test_trace() {
  run "$1" cargo test --locked -p bae-aex-runner --test suites examiner_reads_exr_channels_like_ae_26_2_1 -- --exact --nocapture
}
if [[ "$RUNNER_OS" == Linux ]]; then
  sudo apt-get update -q
  sudo apt-get install -yq libasound2-dev libudev-dev pkg-config libwayland-dev libxkbcommon-dev libfontconfig1-dev libfreetype-dev fonts-liberation
  bash .github/linux.sh
  git apply --whitespace=nowarn -R .github/trace.patch
  build red
  if test_trace old-trace; then exit 1;fi
  grep -a 'examiner_reads_exr_channels_like_ae_26_2_1 .*FAILED' results/old-trace.txt
  grep -a 'SMART_RENDER 81' results/old-trace.txt
  git apply --whitespace=nowarn .github/trace.patch
else
  sed -i '/^\[profile.dev.package."\*"\]/{n;s/opt-level = 2/opt-level = 0/;}' Cargo.toml
fi
build new
test_trace new-trace
grep -a 'examiner_reads_exr_channels_like_ae_26_2_1 .*ok' results/new-trace.txt
if [[ "$RUNNER_OS" == Windows ]]; then
  run clippy cargo clippy --locked -p bae-aex-runner -p bae-aex --all-targets --no-deps -- -D warnings
else
  run clippy cargo clippy --locked -p bae-aex-runner -p bae-aex --all-targets --no-deps
  if grep -F 'src/host/channels.rs:' results/clippy.txt || grep -F 'src/effect/channels.rs:' results/clippy.txt; then exit 1;fi
fi
