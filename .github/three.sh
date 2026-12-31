#!/bin/bash
set -euo pipefail
source .github/functions.sh
export BAE_HOME="$(cygpath -aw "$RUNNER_TEMP/empty-history")"
mkdir -p "$RUNNER_TEMP/empty-history"
cp crates/bae-aex-runner/Cargo.toml measured/base.toml
cp .github/probe_copy.rs crates/bae-aex-runner/examples/probe_copy.rs
printf '\n[[example]]\nname = "probe_copy"\ncrate-type = ["cdylib"]\n' >> crates/bae-aex-runner/Cargo.toml
cargo build --locked -p bae-aex-runner --example probe_copy
rm crates/bae-aex-runner/examples/probe_copy.rs
cp measured/base.toml crates/bae-aex-runner/Cargo.toml
for label in before stack; do
    mkdir -p "measured/$label"
    if [[ "$label" == stack ]]; then git apply .github/history.patch; fi
    # Print the existing timer at microsecond precision on both revisions.
    sed -i 's/{middle:.1} ms each/{middle:.5} ms each/' crates/bae-aex-runner/src/main.rs
    sed -i 's/runner timing: {name} {:.2} ms/runner timing: {name} {:.5} ms/' crates/bae-aex-runner/src/host.rs
    run "runner-$label" cargo build --locked --release -p bae-aex-runner --bin bae-aex-runner
    cp target/release/bae-aex-runner.exe "measured/$label/"
    git restore crates/bae-aex-runner/src/{host,main}.rs
done
python -u .github/three.py | tee results/comparison.txt
