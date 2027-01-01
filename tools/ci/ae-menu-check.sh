#!/usr/bin/env bash
set -euo pipefail
test "${GITHUB_ACTIONS:-}" = true && test "${RUNNER_OS:-}" = Linux || exit 2
export BAE_HOME="$RUNNER_TEMP/press" BAE_LANG=en
mkdir -p "$BAE_HOME"
menu=crates/bae-ui/src/native_menu.rs
status=0
cat tools/ci/ae-menu-perf.rs >> "$menu"
cargo test --locked -p bae-ui --lib -- --test-threads=1 --nocapture \
    paired_closed_menu_cost grouped_menu_opens_on_press context_menu_opens_on_press slide_from_a_layer \
    a_second_right_click_moves || status=1
git restore --source HEAD -- "$menu"
cargo test --locked -p bae-ui-motion --features bae-gpu/vulkan --lib -- --test-threads=1 --nocapture \
    magnification_menu_picks popup_well_opens_on_press timeline_expression_loses_and_regains \
    font_picker_wheel_changes_one_family_or_style || status=1
cargo fmt -p bae-ui -p bae-ui-motion -- --check || status=1
cargo clippy --locked -p bae-ui -p bae-ui-motion --features bae-gpu/vulkan --all-targets --no-deps -- -D warnings || status=1
exit "$status"
