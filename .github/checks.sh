#!/bin/bash
set -euo pipefail
source .github/refs.sh
mkdir -p results "$RUNNER_TEMP/sdk018"
export BAE_HOME="$RUNNER_TEMP/sdk018"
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
  # Only files in an ephemeral CI checkout are changed. Both builds use the same tools.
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
tests)
  failed=0
  aep=( -p bae-interop-ae --test import effect_mask_parade_keeps_reference_order_across_aep_save )
  scripts=( -p bae-script --test scripts -- --test-threads=1
    effect_mask_references_append_replace_and_close_gaps
    removing_one_effect_mask_is_one_undo_step_even_with_duplicates )
  suite=( -p bae-aex-runner --lib -- --test-threads=1
    ocio_working_profile_takes_precedence_over_the_comp_icc_snapshot
    save_uses_the_current_project_and_reports_the_host_error
    playback_reports_the_preview_frame_only_for_the_view_that_plays
    background_items_preserve_both_switches_without_limiting_effects
    requested_item_switches_reach_the_draw
    idle_columns_read_back_a_manual_change
    removing_an_earlier_mask_rejects_stale_streams_even_after_slot_reuse )
  source_at "$base"
  git apply .github/old.patch
  # For the unsafe stale-handle case, use the original draft with streams
  # but without the invalidation fix. No calls are made to After Effects.
  git apply .github/streams.patch
  git apply .github/stale.patch
  red runner 7 "${suite[@]}" || failed=1
  red scripts 2 "${scripts[@]}" || failed=1
  red aep 1 "${aep[@]}" || failed=1
  source_at "$batch"
  # Revert only interrupt routing to exercise the old behaviour with the
  # same progress fixture.
  git restore --source="$base" --worktree -- "$R/src/interrupt.rs"
  red progress 1 -p bae-aex-runner --lib abort_sees_progress_cancellation_until_the_top_dialog_closes || failed=1
  git restore --source="$batch" --worktree -- "$R/src/interrupt.rs"
  green runner 9 "${suite[@]}" abort_sees_progress_cancellation_until_the_top_dialog_closes effect_mask_streams_address_the_second_reference_after_replacement || failed=1
  green host 1 -p bae-aex-host --lib cancelling_the_last_job_leaves_the_previous_and_the_next_alone || failed=1
  green scripts 3 "${scripts[@]}" dropdown_menu_items_are_set_per_effect || failed=1
  green aep 1 "${aep[@]}" || failed=1
  green one-mask 1 -p bae-interop-ae --test aep effect_masks_refer_to_the_layer_mask || failed=1
  green panels 3 -p bae-ui-motion --lib -- --test-threads=1 plugin_playback_reads_the_picture_not_the_indicator plugin_column_changes_follow_comp_tabs_and_preserve_manual_edits a_layer_request_survives_the_script_that_started_it || failed=1
  green save 2 -p bae-shell "${gpu[@]}" --lib idle_effect_save_ -- --test-threads=1 || failed=1
  cat .github/ae106.rs >> crates/bae-render/tests/masks.rs
  green pixels 1 -p bae-render "${gpu[@]}" --test masks effect_references_follow_the_three_measured_ae_106_states -- --nocapture || failed=1
  git restore --source="$batch" --worktree -- crates/bae-render/tests/masks.rs
  cargo clippy --locked --keep-going --no-deps --all-targets -p bae-aex-host -p bae-aex-runner -p bae-shell -p bae-motion -p bae-interop-ae -p bae-ui-motion -p bae-script "${gpu[@]}" --message-format=json > "$RUNNER_TEMP/lints.jsonl" 2>results/clippy-build.log || failed=1
  python .github/touched.py "$RUNNER_TEMP/lints.jsonl" >results/clippy.txt || failed=1
  tail -12 results/clippy.txt
  exit "$failed"
  ;;
tools)
  # This is the separate tools draft. Restore its own complete source tree
  # only after the release and test stages of the stack have finished.
  git restore --source="$tools^" --worktree -- crates apps tools docs Cargo.toml Cargo.lock
  bash .github/linux-tools.sh
  git apply .github/oldtools.patch
  red tools 1 -p bae-aex-runner --lib none_and_camera_are_explicit_tool_selections
  git restore --source="$tools" --worktree -- "$R/src/host/events.rs" crates/bae-ui-motion/src/{effects/plugin_ui,tools/mod,viewer/plugin_handles}.rs "$R/gen/answers.tsv"
  green tools 2 -p bae-aex-runner --lib -- --test-threads=1 none_and_camera_are_explicit_tool_selections tool_selection_is_observable_and_returned_only_once
  green toolbar 2 -p bae-ui-motion --lib -- --test-threads=1 registered_tool_ids_round_trip_through_the_toolbar none_and_camera_survive_another_event_until_a_user_selection
  cargo clippy --locked --keep-going --no-deps --all-targets -p bae-aex-runner -p bae-ui-motion --message-format=json > "$RUNNER_TEMP/tool-lints.jsonl" 2>results/tool-clippy-build.log
  python .github/touched.py "$RUNNER_TEMP/tool-lints.jsonl" .github/tools.delta | tee results/clippy-tools.txt
  ;;
esac
