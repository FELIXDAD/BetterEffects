#!/bin/bash
# Keep a release app with the matching runner for each comparison.
set -euo pipefail
python -m pip install pillow comtypes psutil
cp .github/window_answers.rs crates/bae-aex-runner/examples/window_answers.rs
printf '\n[[example]]\nname = "window_answers"\ncrate-type = ["cdylib"]\n' >> crates/bae-aex-runner/Cargo.toml
cargo build --locked -p bae-aex-runner --example window_answers
rm crates/bae-aex-runner/examples/window_answers.rs
git restore crates/bae-aex-runner/Cargo.toml
if [[ -f .github/input_probe.rs ]]; then
  cp .github/input_probe.rs crates/bae-aex-runner/examples/input_probe.rs
  printf '\n[[example]]\nname = "input_probe"\ncrate-type = ["cdylib"]\n' >> crates/bae-aex-runner/Cargo.toml
  cargo build --locked -p bae-aex-runner --example input_probe
  rm crates/bae-aex-runner/examples/input_probe.rs
  git restore crates/bae-aex-runner/Cargo.toml
fi
for label in $RELEASES; do
  patches=()
  case "$label" in
    before) ;;
    idle) patches=(js idle-on-js);;
    group) patches=(js group-on-js);;
    menus) patches=(startup menus);;
    *) patches=("$label");;
  esac
  for patch in "${patches[@]}"; do git apply ".github/focus-$patch.patch"; done
  mkdir -p "measured/$label"
  cargo build --locked --release -p bae -p bae-aex-runner --bin bae --bin bae-aex-runner 2>&1 | tee "results/release-$label.txt"
  cp target/release/{bae,bae-aex-runner}.exe "measured/$label/"
  wc -c "measured/$label/"*.exe | tee -a results/bytes.txt
  for ((i=${#patches[@]}-1;i>=0;i--)); do git apply -R ".github/focus-${patches[$i]}.patch"; done
done
python -u .github/ci-perf.py 2>&1 | tee results/perf.txt
