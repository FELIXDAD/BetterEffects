#!/bin/bash
set -euo pipefail
source .github/refs.sh
mkdir -p results "$RUNNER_TEMP/sdk018"
R=crates/bae-aex-runner
ext=.exe
gpu=()
if [[ $RUNNER_OS == Linux ]]; then
  ext=
  gpu=(--features bae-gpu/vulkan)
  export XDG_RUNTIME_DIR="$RUNNER_TEMP/desktop"
  mkdir -p "$XDG_RUNTIME_DIR"
  chmod 700 "$XDG_RUNTIME_DIR"
  export BAE_GPU_BACKEND=vulkan
else
  export BAE_GPU_BACKEND=dx12
fi
export BAE_GPU_ADAPTER=software BAE_GPU_VALIDATION=0
run_check() {
  local name=$1
  shift
  echo "== $name =="
  "$@" > "results/$name.log" 2>&1 || { tail -32 "results/$name.log"; return 1; }
  tail -4 "results/$name.log"
}
source_at() {
  # Only files in an ephemeral CI checkout are changed. All three builds use the same tools.
  git restore --source="$1" --worktree -- crates apps tools docs Cargo.toml Cargo.lock
  if [[ $1 == "$base" ]]; then
    git diff --name-only --diff-filter=A -z "$base" "$batch" -- crates | while IFS= read -r -d '' p; do test ! -f "$p"; done
  fi
  if [[ $RUNNER_OS == Linux ]]; then
    bash .github/linux.sh
  else
    sed -i '/^\[profile.dev.package."\*"\]/{n;s/opt-level = 2/opt-level = 0/;}' Cargo.toml
  fi
}
measure() {
  local tag=$1 ref=$2
  source_at "$ref"
  if [[ $tag == d15 ]]; then git apply .github/receipt.patch; fi
  local path="$RUNNER_TEMP/sdk018/$tag"
  mkdir -p "$path"
  local extra=()
  if [[ $RUNNER_OS == Linux ]]; then extra=(-p bae-gpu --features bae-gpu/vulkan); fi
  run_check "release-$tag" cargo build --release --locked -p bae -p bae-aex-runner "${extra[@]}"
  for bin in bae bae-aex-runner; do
    cp "target/release/$bin$ext" "$path/$bin$ext"
    echo "$tag $bin $(wc -c <"$path/$bin$ext")" | tee -a results/bytes.txt
  done
}
red() {
  local name=$1 count=$2
  shift 2
  if run_check "old-$name" cargo test --locked "$@"; then echo "Missing old failure in $name"; return 1; fi
  grep -F "0 passed; $count failed;" "results/old-$name.log"
}
green() {
  local name=$1 count=$2
  shift 2
  run_check "new-$name" cargo test --locked "$@" || return 1
  grep -F "$count passed; 0 failed;" "results/new-$name.log"
}
case "$1" in
size)
  : >results/bytes.txt
  measure base "$base"
  measure d15 "$d15"
  measure batch "$batch"
  python .github/bytes.py | tee results/growth.txt
  ;;
bench)
  run_check plain python .github/benchmark.py
  ;;
tests)
  failed=0
  source_at "$base"
  git apply .github/regressions.patch
  python .github/inject.py base
  green redraw-base 1 -p bae-aex-runner --lib measure_same_control -- --nocapture || failed=1
  red callback 3 -p bae-aex-runner --lib -- --test-threads=1 still_lights_state_intervals an_editor_can_hold_the_input_and_a_selected_texture_at_the_same_time an_effect_is_told_the_shutter_of_a_blurred_layer || failed=1
  red camera 1 -p bae-ui-motion --lib -- --test-threads=1 a_camera_drag_reaches_effect_layer_queries_before_release || failed=1
  source_at "$batch"
  git apply .github/reviewed.patch
  red review-refresh 1 -p bae-aex-host --lib repainting_a_control_that_fetches_frames_stops_on_an_idle_project || failed=1
  red review-runner 3 -p bae-aex-runner --lib -- --test-threads=1 both_sampling_interfaces_finish_zero_edge_samples_before_returning only_a_control_requesting_async_frames_gets_a_second_draw deferred_item_requests_keep_their_time_and_purpose || failed=1
  git apply -R .github/reviewed.patch
  python .github/inject.py batch
  green redraw-batch 1 -p bae-aex-runner --lib measure_same_control -- --nocapture || failed=1
  python .github/timings.py || failed=1
  green host 2 -p bae-aex-host --lib -- --test-threads=1 large_major_versions_sort_above_seven repainting_a_control_that_fetches_frames_stops_on_an_idle_project || failed=1
  green core 3 -p bae-aex --lib -- --test-threads=1 announced_versions_compete_with_static_copies_in_order reported_build_overrides_the_static_version_in_registered_frame_inputs still_lights_only_the_owning_layer_can_confirm_the_state || failed=1
  green runner 15 -p bae-aex-runner --lib -- --test-threads=1 \
    the_first_checkout_starts_one_job_before_the_control_returns \
    menu_descriptions_are_local_to_each_effect_in_a_file \
    asymmetric_item_grids_preserve_the_other_axis_and_alpha \
    layer_checkout_defaults_to_the_precomps_own_remapped_time \
    a_full_checkout_cannot_reuse_the_half_preview_of_the_same_layer \
    layer_checkout_resamples_the_requested_grid_with_signed_origin \
    the_current_item_receives_view_switches_and_its_own_region \
    deferred_item_requests_keep_their_time_and_purpose \
    only_frame_commands_send_panel_refreshes_without_dialog_results \
    both_sampling_interfaces_finish_zero_edge_samples_before_returning \
    an_editor_can_hold_the_input_and_a_selected_texture_at_the_same_time \
    global_setup_reports_the_running_effect_version \
    clipped_controls_finish_input_with_a_title_and_without_painting \
    only_a_control_requesting_async_frames_gets_a_second_draw \
    only_a_port_without_a_view_uses_its_registered_dimensions || failed=1
  green intervals 3 -p bae-aex-runner --lib -- --test-threads=1 an_effect_is_told_the_shutter_of_a_blurred_layer still_lights_state_intervals still_lights_unknown_or_moving_inputs_keep_the_interval || failed=1
  green controls 5 -p bae-ui-motion --lib -- --test-threads=1 \
    a_camera_drag_reaches_effect_layer_queries_before_release \
    only_a_declined_handle_press_reaches_the_selection_tool_once \
    a_layer_request_survives_the_script_that_started_it \
    layer_requests_are_bounded_cancellable_and_collected_once \
    the_redraw_can_collect_its_pending_picture_without_polling || failed=1
  green cache 1 -p bae-render --lib disk_frame_content_tracks_the_installed_effect_build || failed=1
  green input 3 -p bae-render "${gpu[@]}" --test effect_inputs -- --test-threads=1 --nocapture \
    still_lights_checks_the_layer_through_its_parents \
    the_checkout_can_receive_all_texels_while_the_viewer_is_at_half_size \
    an_effect_can_read_the_hidden_layer_in_a_nested_comp_at_its_own_time || failed=1
  green masks 1 -p bae-render "${gpu[@]}" --test masks effect_references_combine_in_parade_order_without_cutting_the_layer -- --nocapture || failed=1
  git restore --source="$batch" --worktree -- crates/bae-aex-runner/src/host/events.rs
  cargo clippy --locked --keep-going --no-deps --all-targets -p bae-aex-host -p bae-aex-runner -p bae-aex -p bae-model -p bae-anim -p bae-render -p bae-ui-motion -p bae-script --message-format=json > "$RUNNER_TEMP/lints.jsonl" 2>results/clippy-build.log || failed=1
  python .github/touched.py "$RUNNER_TEMP/lints.jsonl" >results/clippy.txt || failed=1
  tail -12 results/clippy.txt
  exit "$failed"
  ;;
esac
