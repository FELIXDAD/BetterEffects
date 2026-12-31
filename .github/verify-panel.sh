#!/bin/bash
set -euo pipefail
source .github/functions.sh
export BAE_HOME="$RUNNER_TEMP/light-home"
mkdir -p "$BAE_HOME"
if [[ $RUNNER_OS == Windows ]]; then export BAE_HOME="$(cygpath -aw "$BAE_HOME")"; fi
git restore --source=HEAD -- crates
rm -f crates/bae-aex-runner/examples/light_bench.rs crates/bae-aex-runner/examples/light_history.rs crates/bae-aex-runner/examples/probe_copy.rs crates/bae-aex-host/src/history.rs
# #3507 has its own source tree for both halves of the panel comparison.
git apply .github/panel.patch
if [[ $RUNNER_OS == Linux ]]; then
    git apply -R .github/green.patch
    git apply .github/red.patch
    test_case old-press bae-ui-motion lib a_hovering_handle_cannot_swallow_a_returned_press_or_its_release
    grep -F 'assertion' results/old-press.txt
    git apply -R .github/red.patch
    git apply .github/green.patch
fi
test_case press bae-ui-motion lib a_hovering_handle_cannot_swallow_a_returned_press_or_its_release
if [[ $RUNNER_OS == Windows ]]; then
    run viewer-clippy cargo clippy --locked -p bae-ui-motion --all-targets --no-deps -- -D warnings
fi
git apply -R .github/panel.patch
git diff --exit-code HEAD -- crates/bae-ui-motion
