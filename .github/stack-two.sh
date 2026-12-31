#!/bin/bash
set -euo pipefail
source .github/functions.sh

later=(idle group menus cancel handled keys progress layer-source gpu-flags arbitrary refresh info)
reverse=(info refresh arbitrary gpu-flags layer-source progress keys handled cancel menus group idle)
targets=(-p bae-aex-runner -p bae-aex-host -p bae-aex -p bae-ui -p bae-ui-motion -p bae-ipc -p bae-render)
if [[ "$RUNNER_OS" == Windows ]]; then
  run clippy cargo clippy --locked "${targets[@]}" -p bae-shell --all-targets --no-deps -- -D warnings
else
  echo "Resume after 52919629545"
fi
if [[ "$RUNNER_OS" == Linux ]]; then
test_case refresh bae-ui-motion lib a_refresh_with_a_new_drawing_needs_no_second_draw
build gpu declares_directx
test_case gpu-flag bae-aex-runner declares_directx directx_requires_the_plugin_flag_and_enabled_gpu_rendering
test_case gpu-fallback bae-aex-runner declares_directx each_frame_chooses_between_smart_render_and_gpu

else
  source .github/extra-tests.sh
fi
test_case idle bae-aex-runner lib idle_scripts_retain_their_utf8_results
for k in group menus cancel handled keys; do cases "$k" ""; done
test_case retired bae-aex lib a_menu_process_gets_thirty_seconds_after_its_last_window_closes
test_case stopped bae-aex lib an_obsolete_preview_is_unfinished_even_after_a_forced_stop
test_case kept bae-aex lib a_cooperative_stop_keeps_the_runner
if [[ "$RUNNER_OS" == Linux ]]; then
  f=crates/bae-ui-motion/src/tests/playback_worker.rs
  cp "$f" measured/after-worker.rs
  sed -i '/fn a_cancelled_scrub_frame_is_never_shown_or_cached_and_renders_again()/,/^}/s/^        return;$/        panic!("no software GPU");/' "$f"
  grep -F 'panic!("no software GPU")' "$f"
  test_case scrub bae-ui-motion lib a_cancelled_scrub_frame_is_never_shown_or_cached_and_renders_again
  cp measured/after-worker.rs "$f"
else
  f=crates/bae-aex-runner/examples/asks_first.rs
  cp "$f" measured/after-group.rs
  cp .github/group-test.rs "$f"
  build group asks_first
  cp measured/after-group.rs "$f"
  cp target/debug/examples/asks_first.dll measured/group.dll
fi
for k in "${reverse[@]}"; do restore "$k"; done
