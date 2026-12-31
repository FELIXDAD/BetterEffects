#!/bin/bash
# Keep a release app with the matching runner for each comparison.
set -euo pipefail
cp crates/bae-aex-runner/Cargo.toml measured/base.toml
python -m pip install pillow comtypes psutil
cp .github/probe_copy.rs crates/bae-aex-runner/examples/probe_copy.rs
printf '\n[[example]]\nname = "probe_copy"\ncrate-type = ["cdylib"]\n' >> crates/bae-aex-runner/Cargo.toml
cargo build --locked -p bae-aex-runner --example probe_copy
rm crates/bae-aex-runner/examples/probe_copy.rs
cp measured/base.toml crates/bae-aex-runner/Cargo.toml
if [[ -f .github/input_probe.rs ]]; then
  cp .github/input_probe.rs crates/bae-aex-runner/examples/input_probe.rs
  printf '\n[[example]]\nname = "input_probe"\ncrate-type = ["cdylib"]\n' >> crates/bae-aex-runner/Cargo.toml
  cargo build --locked -p bae-aex-runner --example input_probe
  rm crates/bae-aex-runner/examples/input_probe.rs
  cp measured/base.toml crates/bae-aex-runner/Cargo.toml
fi
for label in before stack; do
  mkdir -p "measured/$label"
  if [[ "$label" == stack ]]; then
    for part in idle group menus cancel handled keys progress layer-source gpu-flags arbitrary refresh info; do git apply ".github/focus-$part.patch"; done
  fi
  cargo build --locked --release -p bae-aex-runner --bin bae-aex-runner -p bae --bin bae 2>&1 | tee "results/release-$label.txt"
  cp target/release/bae-aex-runner.exe target/release/bae.exe "measured/$label/"
  wc -c "measured/$label/bae-aex-runner.exe" "measured/$label/bae.exe" | tee -a results/bytes.txt
done
python -u .github/ci-perf.py 2>&1 | tee results/perf.txt
