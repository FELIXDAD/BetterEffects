#!/bin/bash
set -euo pipefail
function progress_time {
  local name=$1
  if [[ "$RUNNER_OS" == Windows ]]; then
    export BAE_UPDATE_TIMES="$(cygpath -aw "results/100k-$name.txt")"
  else
    export BAE_UPDATE_TIMES="$PWD/results/100k-$name.txt"
  fi
  build "time-$name" window_answers
  test_case "bench-$name" bae-aex-runner suites updates_across_the_runner_pipe
  cat "results/100k-$name.txt"
  unset BAE_UPDATE_TIMES
}
p=crates/bae-aex-runner
cp "$p/examples/window_answers.rs" measured/after-example.rs
cp "$p/tests/suites.rs" measured/after-suites.rs
git apply -R .github/throttle.patch
if [[ "$RUNNER_OS" == Linux ]]; then
  build deadline window_answers
  test_case old-deadline bae-aex-runner suites cancelling_an_analysis_leaves_no_window_and_the_next_frame_works
fi
python .github/progress-bench.py
progress_time before
git apply .github/throttle.patch
progress_time after
cp measured/after-example.rs "$p/examples/window_answers.rs"
cp measured/after-suites.rs "$p/tests/suites.rs"
build progress window_answers
test_case optional bae-aex-runner suites optional_windows_keep_working_without_a_desktop_host
test_case stacked bae-aex-host lib cancelling_the_last_job_leaves_the_previous_and_the_next_alone
test_case analysis bae-aex-runner suites cancelling_an_analysis_leaves_no_window_and_the_next_frame_works
if [[ "$RUNNER_OS" == Windows ]]; then cp target/debug/examples/window_answers.dll measured/progress.dll; fi
if [[ "$RUNNER_OS" == Linux ]]; then
  f=$p/src/host/arbitrary.rs
  cp "$f" measured/after-arbitrary.rs
  sed -i '/fn new_arbitrary(/,/^    }/c\    fn new_arbitrary(&self, _: usize) -> Option<ae::PF_ArbitraryH> { None }' "$f"
  sed -i '/if arb.dephault.is_null()/,/arb.value = made;/s/self.copy(index, arb.dephault)?/return None;/' "$f"
  test_case old-new bae-aex-runner lib an_absent_default_is_created_and_disposed
  test_case old-copy bae-aex-runner lib a_private_copy_protects_the_default_even_if_the_plugin_aliased_it
  cp measured/after-arbitrary.rs "$f"
  sed -i '/&& bytes == before.as_slice()/d' "$f"
  test_case old-compare bae-aex-runner lib an_equal_comparison_never_discards_new_serialized_bytes
  cp measured/after-arbitrary.rs "$f"
  f=$p/src/host.rs
  cp "$f" measured/after-host.rs
  sed -i 's/frame.solid_sources.contains(\&(index as u32))/false/' "$f"
  test_case old-solid bae-aex-runner lib a_solid_source_keeps_its_flag_on_both_layer_parameters
  cp measured/after-host.rs "$f"
  f=$p/src/host/dialog.rs
  cp "$f" measured/after-dialog.rs
  sed -i 's/result.info = interaction.take_info();/drop(interaction);/' "$f"
  test_case old-info bae-aex-runner lib an_effect_writes_info_during_a_preset_change_and_update
  cp measured/after-dialog.rs "$f"
  f=crates/bae-ui-motion/src/effects/plugin_ui.rs
  cp "$f" measured/after-plugin-ui.rs
  sed -i 's/look.refreshed = serial;/let _ = serial;/' "$f"
  test_case old-refresh bae-ui-motion lib a_refresh_with_a_new_drawing_needs_no_second_draw
  cp measured/after-plugin-ui.rs "$f"
fi
test_case new-value bae-aex-runner lib an_absent_default_is_created_and_disposed
test_case copy-value bae-aex-runner lib a_private_copy_protects_the_default_even_if_the_plugin_aliased_it
test_case compare-value bae-aex-runner lib an_equal_comparison_never_discards_new_serialized_bytes
test_case reopen bae-aex lib editor_bytes_survive_undo_redo_and_reopening
test_case solid bae-aex-runner lib a_solid_source_keeps_its_flag_on_both_layer_parameters
test_case source-slots bae-aex lib cached_layer_slots_follow_the_binding_and_keep_the_plugin_index
test_case info bae-aex-runner lib an_effect_writes_info_during_a_preset_change_and_update
test_case event-info bae-aex-runner lib a_plugin_draws_its_control_and_follows_the_pointer
test_case refresh bae-ui-motion lib a_refresh_with_a_new_drawing_needs_no_second_draw
build gpu declares_directx
test_case gpu-flag bae-aex-runner declares_directx directx_requires_the_plugin_flag_and_enabled_gpu_rendering
test_case gpu-fallback bae-aex-runner declares_directx each_frame_chooses_between_smart_render_and_gpu
