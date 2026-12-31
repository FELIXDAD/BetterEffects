#!/bin/bash
set -euo pipefail
mkdir -p results measured/before measured/padding
bin=bae-aex-runner
if [[ "$RUNNER_OS" == Linux ]]; then
  sudo apt-get update -q
  sudo apt-get install -yq libasound2-dev libudev-dev pkg-config libwayland-dev libxkbcommon-dev libfontconfig1-dev libfreetype-dev fonts-liberation
  bash .github/ci-linux.sh
else
  bin=bae-aex-runner.exe
  sed -i '/^\[profile.dev.package."\*"\]/{n;s/opt-level = 2/opt-level = 0/;}' Cargo.toml
fi
run() {
  local key=$1
  shift
  "$@" 2>&1 | tee "results/$key.txt"
}
for label in before padding; do
  if [[ "$label" == padding ]]; then git apply .github/compact.patch; fi
  run "release-$label" cargo build --locked --release -p bae-aex-runner --bin bae-aex-runner
  cp "target/release/$bin" "measured/$label/$bin"
  wc -c "measured/$label/$bin" | tee -a results/bytes.txt
done
delta=$(( $(wc -c < "measured/padding/$bin") - $(wc -c < "measured/before/$bin") ))
printf 'change %d\n' "$delta" | tee -a results/bytes.txt
if [[ "$RUNNER_OS" == Windows ]]; then
  run clippy cargo clippy --locked -p bae-aex-runner --all-targets --no-deps -- -D warnings
else
  run check cargo check --locked -p bae-aex-runner --all-targets
fi
cat .github/trace-extra.rs >> crates/bae-aex-runner/src/padding.rs
BAE_AEX_TRACE=calls run traced cargo test --locked -p bae-aex-runner --lib tracing_preserves_the_eighth_extension_across_versions -- --test-threads=1 --nocapture
grep -F '1 passed' results/traced.txt
grep -F 'callback not provided: PF Handle Suite #13' results/traced.txt
# Exercise the last reserved position on a real effect, including direct callbacks.
cp .github/eighth.rs crates/bae-aex-runner/examples/asks_for_more.rs
cp .github/lasting.rs crates/bae-aex-runner/tests/extension_slots.rs
run effect cargo build --locked -p bae-aex-runner --bin bae-aex-runner --example asks_for_more
run frame cargo test --locked -p bae-aex-runner --test extension_slots the_last_reserved_slot_keeps_the_next_frame_working
grep -F '1 passed' results/frame.txt
if [[ "$RUNNER_OS" == Windows && "$delta" -le 30000 ]]; then
  python -m pip install pillow comtypes psutil
  cp .github/window_answers.rs crates/bae-aex-runner/examples/window_answers.rs
  printf '\n[[example]]\nname = "window_answers"\ncrate-type = ["cdylib"]\n' >> crates/bae-aex-runner/Cargo.toml
  run probe cargo build --locked -p bae-aex-runner --example window_answers
  # The app has no dependency on the runner. Use one and the same executable for both.
  run app cargo build --locked --release -p bae --bin bae
  for label in before padding; do
    cp target/release/bae.exe "measured/$label/"
    wc -c "measured/$label/bae.exe" | tee -a results/bytes.txt
  done
  run perf python -u .github/ci-perf.py target/release/bae.exe
fi
