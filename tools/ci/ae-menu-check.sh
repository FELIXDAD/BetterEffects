#!/usr/bin/env bash
set -euo pipefail
test "${GITHUB_ACTIONS:-}" = true && test "${RUNNER_OS:-}" = Linux || exit 2
export BAE_HOME="$RUNNER_TEMP/menus-$1" BAE_LANG=en
mkdir -p "$BAE_HOME"
mapfile -t files < <(git diff --name-only "$BASE" HEAD -- crates)
if [[ $1 == old ]]; then
    git restore --source "$BASE" -- "${files[@]}"
    git apply tools/ci/ae-menu-red.patch
else
    git restore --source HEAD -- "${files[@]}"
fi
cat tools/ci/ae-menu-perf.rs >> crates/bae-ui/src/native_menu.rs
status=0
cargo test --locked --no-fail-fast -p bae-ui -p bae-ui-motion --features bae-gpu/vulkan --lib -- --test-threads=1 --nocapture \
    menu_closed_cost grouped_menu_opens_on_press context_menu_opens_on_press slide_from_a_layer \
    magnification_menu_picks popup_well_opens_on_press timeline_expression_loses_and_regains \
    ${2-} || status=1
cargo test --locked -p bae-interop-ae --test import -- --test-threads=1 --nocapture explicit_no_layer_is_valid || status=1
if [[ $1 == new ]]; then
    git restore --source HEAD -- crates/bae-ui/src/native_menu.rs
    cargo fmt -p bae-ui -p bae-ui-motion -p bae-interop-ae -- --check || status=1
    cargo clippy --locked -p bae-ui -p bae-ui-motion -p bae-interop-ae --features bae-gpu/vulkan --all-targets -- -D warnings || status=1
fi
exit "$status"
