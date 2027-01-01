#!/usr/bin/env bash
set -euo pipefail
test "${GITHUB_ACTIONS:-}" = true && test "${RUNNER_OS:-}" = Linux || exit 2
export BAE_HOME="$RUNNER_TEMP/press" BAE_LANG=en
mkdir -p "$BAE_HOME"
src=crates/bae-interop-ae/src/import.rs
menu=crates/bae-ui/src/native_menu.rs
verify_file() {
    local actual
    actual=$(git hash-object "$src")
    echo "Expected $1 and compiled with $actual"
    test "$actual" = "$1"
}
old=0f9987b0f6f8f291d81f27a1e137ac36159914a4
new=e8b1f57b4f90d64cd640b33974708aa3d3e532e7
check_layer() {
    cargo test --locked -p bae-interop-ae --test import -- --test-threads=1 --nocapture explicit_no_layer_is_valid
}
trap 'git restore --source HEAD -- "$src" "$menu"' EXIT
verify_file "$new"
sed -i '/Explicit None overrides an effect/d; /ParamKind::Layer, Value::String(s)) if s.is_empty() => v.clone(),/d' "$src"
verify_file "$old"
result=0
check_layer 2>&1 | tee "$RUNNER_TEMP/old.log" || result=$?
verify_file "$old"
git restore --source HEAD -- "$src"
verify_file "$new"
echo "baseline exit $result"
if grep -q '^test result: FAILED. 0 passed; 1 failed' "$RUNNER_TEMP/old.log"; then
    echo "Old explicit None warning reproduced"
elif grep -q '^test result: ok. 1 passed' "$RUNNER_TEMP/old.log"; then
    echo "Old explicit None warning did not reproduce"
else
    echo "Unable to test the old importer"
    exit 1
fi
status=0
check_layer || status=1
verify_file "$new"
cat tools/ci/ae-menu-perf.rs >> "$menu"
cargo test --locked --no-fail-fast -p bae-ui -p bae-ui-motion --features bae-gpu/vulkan --lib -- --test-threads=1 --nocapture \
    paired_closed_menu_cost grouped_menu_opens_on_press context_menu_opens_on_press slide_from_a_layer \
    a_second_right_click_moves magnification_menu_picks popup_well_opens_on_press timeline_expression_loses_and_regains || status=1
git restore --source HEAD -- "$menu"
cargo fmt -p bae-ui -p bae-ui-motion -p bae-interop-ae -- --check || status=1
cargo clippy --locked -p bae-ui -p bae-ui-motion -p bae-interop-ae --features bae-gpu/vulkan --all-targets --no-deps -- -D warnings || status=1
exit "$status"
