#!/bin/bash
set -euo pipefail
source .github/functions.sh
export BAE_HOME="$(cygpath -aw "$RUNNER_TEMP/empty-BAE")"
mkdir -p "$RUNNER_TEMP/empty-BAE"
cp .github/light_history.rs crates/bae-aex-runner/examples/light_history.rs
run effect cargo build --locked -p bae-aex-runner --example light_history
git restore crates/bae-aex-runner/examples/light_history.rs
run app cargo build --locked -p bae --bin bae -p bae-aex-runner --bin bae-aex-runner
run compare python -u .github/run.py target/debug results/bae
