#!/bin/bash
set -euo pipefail
source .github/functions.sh

later=(idle group menus cancel handled keys progress layer-source gpu-flags arbitrary refresh info)
reverse=(info refresh arbitrary gpu-flags layer-source progress keys handled cancel menus group idle)
targets=(-p bae-aex-runner -p bae-aex-host -p bae-aex -p bae-ui -p bae-ui-motion -p bae-ipc -p bae-render)
if [[ "$RUNNER_OS" == Windows ]]; then
  run clippy cargo clippy --locked "${targets[@]}" -p bae-shell --all-targets --no-deps -- -D warnings
else
  echo "Resume the last Linux test from 52922447619 with Vulkan enabled"
  export BAE_REQUIRE_GPU=1
  run scrub cargo test --locked -p bae-ui-motion --features bae-gpu/vulkan --lib a_cancelled_scrub_frame_is_never_shown_or_cached_and_renders_again -- --test-threads=1 --nocapture
  grep -F '1 passed' results/scrub.txt
  exit 0
fi
  source .github/extra-tests.sh
  test_case idle bae-aex-runner lib idle_scripts_retain_their_utf8_results
  for k in group menus cancel; do cases "$k" ""; done
for k in handled keys; do cases "$k" ""; done
test_case retired bae-aex lib a_menu_process_gets_thirty_seconds_after_its_last_window_closes
test_case stopped bae-aex lib an_obsolete_preview_is_unfinished_even_after_a_forced_stop
test_case kept bae-aex lib a_cooperative_stop_keeps_the_runner
  f=crates/bae-aex-runner/examples/asks_first.rs
  cp "$f" measured/after-group.rs
  cp .github/group-test.rs "$f"
  build group asks_first
  cp measured/after-group.rs "$f"
  cp target/debug/examples/asks_first.dll measured/group.dll
for k in "${reverse[@]}"; do restore "$k"; done
