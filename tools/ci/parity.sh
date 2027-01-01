#!/usr/bin/env bash
# Run only in the temporary Actions checkout, after the coordinator releases the queue.
set -euo pipefail
[[ "${GITHUB_ACTIONS:-}" == true && "${RUNNER_OS:-}" == Linux ]] || exit 2
case "${1:-}" in
  old|new) phase=$1 ;;
  *) exit 2 ;;
esac
export BAE_HOME="$RUNNER_TEMP/bae-parity-$phase"
export BAE_LANG=en
mkdir -p "$BAE_HOME"
run_cases() {
  local package="$1" target="$2" log="$RUNNER_TEMP/$phase-$1-$2.log"
  shift 2
  local suite=(--lib)
  if [[ "$target" != lib ]]; then suite=(--test "$target"); fi
  local status=0
  cargo test --locked -p "$package" "${suite[@]}" -- --nocapture --test-threads=1 "$@" 2>&1 | tee "$log" || status=$?
  grep -Eq 'test result: (ok|FAILED)\. [0-9]+ passed' "$log" || { failed=1; return; }
  if grep -Fq '. 0 passed; 0 failed' "$log"; then failed=1; return; fi
  if [[ "$phase" == new && $status != 0 ]]; then failed=1; fi
}
failed=0
motion=(
  live_update_crops_a_new_mask_while_the_pointer_is_still_down
  font_picker_wheel_changes_one_family_or_style_and_undo_restores_the_text
  items_dropped_on_new_folder_select_just_the_folder
  menu_items_grey_and_check_like_ae
  edit_menu_duplicate_ends_expression_editing_before_copying_the_layer
)
render=(mask_motion_blur_keeps_a_still_prefix_when_only_expansion_changes mask_motion_blur_samples_expansion_like_a_moving_path)
if [[ "$phase" == old ]]; then
  motion+=(rotation_speed_snap_with_the_other_selected_key_at_zero)
else
  motion+=(shape_tools_on_other_layers_or_with_tool_creates_mask_make_masks
    an_emptied_expression_is_gone_and_cmd_d_repeats_a_line
    font_style_popup_fits_the_longest_name_and_shrinks_with_the_family
    a_new_folder_waits_for_its_name)
  render+=(mask_motion_blur_matches_ae expansion_grows_with_round_corners_and_shrinks_with_sharp_ones)
  if [[ "${RECHECK_29:-0}" == 1 ]]; then motion+=(rotation_speed_snap_with_the_other_selected_key_at_zero); fi
  cargo fmt -p bae-ui -p bae-ui-motion -p bae-render -- --check || failed=1
  cargo clippy --locked -p bae-ui -p bae-ui-motion -p bae-render --all-targets --no-deps -- -D warnings || failed=1
  sed -i '/let ramp: Vec<_> = (160\.\.320)/i\            eprintln!("right edge {from:?} to {to:?} {:?}", (start..start + 8).map(|x| img.alpha(x, 120)).collect::<Vec<_>>());' crates/bae-render/tests/masks.rs
  sed -i '/assert!(max <= 6, "{from} to {to}/i\        eprintln!("alpha diff {from} to {to}: {max}");' crates/bae-render/tests/masks.rs
  run_cases bae-ui lib the_wheel_over_the_tabs_changes_the_one_in_front
  run_cases bae-render lib a_kept_feather_raster_follows_its_mask
fi
run_cases bae-ui-motion lib "${motion[@]}"
run_cases bae-render masks "${render[@]}"
cargo test --locked -p bae-render --lib fixed_expansion_shutter_cost -- --ignored --nocapture || failed=1
exit "$failed"
