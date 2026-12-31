#!/bin/bash
set -euo pipefail
source .github/functions.sh
git diff --exit-code HEAD -- apps crates
export BAE_HOME="$(cygpath -aw "$RUNNER_TEMP/light-home")"
python -m pip install pillow comtypes psutil
cp crates/bae-aex-runner/Cargo.toml measured/base.toml
cp .github/probe_copy.rs crates/bae-aex-runner/examples/probe_copy.rs
printf '\n[[example]]\nname = "probe_copy"\ncrate-type = ["cdylib"]\n' >> crates/bae-aex-runner/Cargo.toml
cargo build --locked -p bae-aex-runner --example probe_copy
rm crates/bae-aex-runner/examples/probe_copy.rs
cp measured/base.toml crates/bae-aex-runner/Cargo.toml
for label in before uncached stack; do
    mkdir -p "measured/$label"
    if [[ "$label" == uncached ]]; then git apply .github/uncached.patch; fi
    if [[ "$label" == stack ]]; then git apply .github/history.patch; fi
    run "release-$label" cargo build --locked --release -p bae --bin bae -p bae-aex-runner --bin bae-aex-runner
    cp target/release/{bae,bae-aex-runner}.exe "measured/$label/"
    wc -c "measured/$label"/*.exe | tee -a results/bytes.txt
    if [[ "$label" != before ]]; then
        cp crates/bae-aex-runner/src/main.rs measured/original.rs
        python .github/instrument.py
        run "count-$label" cargo build --locked --release -p bae-aex-runner --bin bae-aex-runner
        mkdir -p "measured/counted-$label"
        cp target/release/{bae,bae-aex-runner}.exe "measured/counted-$label/"
        cp measured/original.rs crates/bae-aex-runner/src/main.rs
    fi
    if [[ "$label" == uncached ]]; then git apply -R .github/uncached.patch; fi
done
run history-answers python -u .github/run-windows.py measured/stack results/after
