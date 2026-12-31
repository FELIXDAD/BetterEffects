#!/usr/bin/env bash
# Run only on a disposable Windows desktop. Never put raw desktop logs in artifacts.
set -euo pipefail
export CARGO_BUILD_JOBS=4
mode=$1
failed=0
base=7b2d4eb1837
exe=target/release/bae.exe
mkdir -p results/sizes
run() {
  local name=$1
  shift
  echo "=== $name ==="
  "$@" 2>&1 | tee "results/$name.log" | tail -30 || { echo "::error::$name failed"; failed=1; }
}
restore() {
  git restore --source="$1" -- crates
  git diff --exit-code "$1" -- crates
}
bounded() {
  python -c 'import subprocess as s,sys;sys.exit(s.run(sys.argv[1:],timeout=420).returncode)' "$@"
}
window() {
  local label=$1 case=$2
  shift 2
  run "$label" bounded python -u tools/windows/eight016.py "$exe" "results/$label" "$case" "$@"
}
test_case() {
  local goal=$1 crate=$2 kind=$3
  shift 3
  local log="results/$mode-$crate-$kind.log" target=(--lib) status=0
  if [[ "$kind" != lib ]]; then target=(--test "$kind"); fi
  cargo --config 'profile.dev.package."*".opt-level=0' test --locked -p "$crate" "${target[@]}" -- "$@" --test-threads=1 > "$log" 2>&1 || status=$?
  tail -48 "$log"
  if [[ "$goal" == ok && $status != 0 ]]; then failed=1; fi
  for test_name in "$@"; do
    grep -Fq "$test_name ... $goal" "$log" || { echo "::error::$test_name did not report $goal"; failed=1; }
  done
}
case "$mode" in
  before|after)
    if [[ "$mode" == before ]]; then restore "$base"; else restore HEAD; fi
    run "build-$mode" cargo xtask size --no-breakdown --json "results/sizes/$mode.json"
    test -s "results/sizes/$mode.json" && test -f "$exe" || exit 1
    if [[ "$mode" == before ]]; then
      window old-title Transform baseline
      window old-folded Keys baseline
    else
      window title Transform
      window folded Keys
      window xyz XYZ
      window panel Click
      run webview bounded python -u tools/windows/eight016_cep.py "$exe" work/cep
    fi
    ;;
  red)
    # Keep the new tests. The old dock lacks the test's tab_drop trait;
    # the real Windows baseline above exercises both old targets instead.
    restore HEAD
    git restore --source="$base" -- crates/bae-cep/src/bridge.js crates/bae-extendscript/src/vm.rs \
      crates/bae-script/src/{native.rs,host.rs,prelude.js,project_services.js} \
      crates/bae-ui-motion/src/actions.rs crates/bae-ui-motion/src/timeline/keys.rs
    if node --test --test-name-pattern='what goes wrong in a page' crates/bae-cep/tests/node.test.cjs > results/old-page.log 2>&1 || ! grep -Fq 'script tags: 2' results/old-page.log; then
      tail -60 results/old-page.log
      failed=1
    fi
    test_case FAILED bae-script lib a_panel_startup_error_locates_the_access_without_private_data
    test_case FAILED bae-script scripts key_selected_reports_the_actual_index_range
    test_case FAILED bae-ui-motion lib scripts_can_read_system_strings_without_command_access shift_deselecting_the_last_slider_key_keeps_its_row_and_effect center_anchor_under_a_rotated_parent_with_split_position
    ;;
  green)
    restore HEAD
    run new-page node --test --test-name-pattern='what goes wrong in a page|a page may take every name' crates/bae-cep/tests/node.test.cjs
    test_case ok bae-script lib a_panel_startup_error_locates_the_access_without_private_data panel_callback_locates_null_access_for_only_the_failed_click
    test_case ok bae-script scripts key_selected_reports_the_actual_index_range one_undo_restores_non_adjacent_scale_eases
    test_case ok bae-ui-motion lib scripts_can_read_system_strings_without_command_access shift_deselecting_the_last_slider_key_keeps_its_row_and_effect center_anchor_under_a_rotated_parent_with_split_position what_is_selected_or_dragged_onto_the_panel_is_saved
    test_case ok bae-motion preset ffx_path_parameter_follows_its_mask
    test_case ok bae-motion commands preset_effects_come_with_their_switch_and_mask
    ;;
  *) exit 2 ;;
esac
exit "$failed"
