#!/bin/bash
# Keep the old comparison and the independent background timer test separate.
set -euo pipefail
source .github/functions.sh
export BAE_HOME="$(cygpath -aw "$RUNNER_TEMP/empty-bae")"
mkdir -p "$RUNNER_TEMP/empty-bae"
cp crates/bae-aex-runner/Cargo.toml measured/runner.toml
cp .github/light_history.rs crates/bae-aex-runner/examples/light_history.rs
printf '\n[[example]]\nname = "light_history"\ncrate-type = ["cdylib"]\n' >> crates/bae-aex-runner/Cargo.toml
run probe cargo build --locked -p bae-aex-runner --example light_history
cp measured/runner.toml crates/bae-aex-runner/Cargo.toml
rm crates/bae-aex-runner/examples/light_history.rs
git diff --exit-code HEAD -- apps crates
run before cargo build --locked --release -p bae --bin bae -p bae-aex-runner --bin bae-aex-runner
mkdir -p measured/before
cp target/release/{bae,bae-aex-runner}.exe measured/before/
wc -c measured/before/*.exe | tee results/before-bytes.txt
run answers python -u .github/run-windows.py measured/before results/before
