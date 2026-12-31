#!/bin/bash
set -euo pipefail
source .github/functions.sh
export BAE_HOME="$RUNNER_TEMP/light-home"
mkdir -p "$BAE_HOME"
if [[ $RUNNER_OS == Windows ]]; then export BAE_HOME="$(cygpath -aw "$BAE_HOME")"; fi
# #3487 on next/0.2.16 alone. Do not mix the panel changes in the executable sizes.
git apply .github/history.patch
run history-collector cargo test --locked -p bae-aex-runner --lib light_history -- --test-threads=1
grep -F '4 passed' results/history-collector.txt
run history-planner cargo test --locked -p bae-aex --lib effect::moments::tests -- --test-threads=1
grep -F '4 passed' results/history-planner.txt
run history-transfer cargo test --locked -p bae-aex-host --lib history::tests -- --test-threads=1
grep -F '4 passed' results/history-transfer.txt
test_case history-report bae-render lib approximate_scene_values_are_a_warning_for_a_drawn_effect
test_case history-ink bae-effects lib what_wraps_an_effect_passes_every_method_on
if [[ $RUNNER_OS == Windows ]]; then
    run history-clippy cargo clippy --locked -p bae-render -p bae-effects -p bae-ui-motion -p bae-aex -p bae-aex-host -p bae-aex-runner --no-deps --all-targets -- -D warnings
else
    run history-all cargo check --locked -p bae-aex -p bae-aex-host -p bae-aex-runner -p bae-ui-motion --all-targets
fi
run history-build cargo build --locked -p bae-aex-runner --example light_history
cp crates/bae-aex-runner/Cargo.toml measured/with-history.toml
python .github/bench-setup.py
run bench-build cargo build --locked -p bae-aex-runner --example light_bench
rm crates/bae-aex-runner/examples/light_bench.rs
cp measured/with-history.toml crates/bae-aex-runner/Cargo.toml
git apply -R .github/history.patch
