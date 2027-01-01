#!/bin/bash
set -euo pipefail
export BAE_HOME="$(cygpath -aw "$RUNNER_TEMP/empty-BAE")"
mkdir -p "$RUNNER_TEMP/empty-BAE"
viewer=crates/bae-ui-motion/src/viewer/tests/view3d.rs
runner=crates/bae-aex-runner
probe=$runner/examples/light_history.rs
test ! -e "$probe"
trap 'git restore --worktree -- "$viewer" "$runner/Cargo.toml"; rm -f "$probe"' EXIT
cat .github/drag.rs >> "$viewer"
run orbit cargo test --locked -p bae-ui-motion --lib three_camera_queries_with_the_pointer_still_down -- --show-output --test-threads=1 || failed=1
git restore --worktree -- "$viewer"
grep '^Orbit' results/orbit.log > results/orbit.tsv || failed=1
test "$(wc -l <results/orbit.tsv)" -eq 3 || failed=1
run active cargo test --locked -p bae-aex-runner --lib the_effect_sees_the_active_camera || failed=1
grep 'the_effect_sees_the_active_camera ... ok' results/active.log || failed=1
if run app cargo build --locked -p bae --bin bae -p bae-aex-runner --bin bae-aex-runner; then
    cp .github/light_history.rs "$probe"
    printf '\n[[example]]\nname = "light_history"\ncrate-type = ["cdylib"]\n' >> "$runner/Cargo.toml"
    if run lights cargo build --locked -p bae-aex-runner --example light_history; then
        run compare python -u .github/run.py target/debug results/bae || failed=1
        test -s results/bae/answers.tsv || failed=1
        test "$(find results/bae -maxdepth 1 -name 'test*.png' | wc -l)" -eq 6 || failed=1
        rm -f results/bae/plug-ins/light_history.aex
    else failed=1; fi
else failed=1; fi
