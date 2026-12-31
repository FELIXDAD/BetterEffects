#!/bin/bash
set -euo pipefail
python -m pip install pillow comtypes psutil
cp .github/window_answers.rs crates/bae-aex-runner/examples/window_answers.rs
printf '\n[[example]]\nname = "window_answers"\ncrate-type = ["cdylib"]\n' >> crates/bae-aex-runner/Cargo.toml
cargo build --locked -p bae-aex-runner --example window_answers
rm crates/bae-aex-runner/examples/window_answers.rs
git restore crates/bae-aex-runner/Cargo.toml
for label in before js; do
  mkdir -p "measured/$label"
  if [[ "$label" == js ]]; then
    for part in padding early startup js; do git apply ".github/focus-$part.patch"; done
    cargo build --locked --release -p bae-aex-runner --bin bae-aex-runner 2>&1 | tee "results/runner-$label.txt"
    cp target/release/bae-aex-runner.exe "measured/$label/"
    wc -c "measured/$label/bae-aex-runner.exe" | tee -a results/bytes.txt
  fi
  cargo build --locked --release -p bae --bin bae 2>&1 | tee "results/release-$label.txt"
  cp target/release/bae.exe "measured/$label/"
  wc -c "measured/$label/bae.exe" | tee -a results/bytes.txt
done
python -u .github/ci-perf.py 2>&1 | tee results/perf.txt
