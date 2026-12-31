#!/bin/bash
set -euo pipefail
source .github/functions.sh
python3 .github/red-history.py
test_case old-collect bae-aex-runner lib collect_a_whole_light_history_before_retrying
test_case old-overlap bae-aex-runner lib a_light_history_retry_includes_the_times_that_already_arrived
grep -F 'left: [2.0]' results/old-overlap.txt
test_case old-moments bae-aex lib one_frame_can_ask_for_two_hundred_past_light_positions
test_case old-seek bae-aex lib a_seek_cannot_crowd_out_the_times_the_lights_just_asked_for
grep -F 'missing requested time' results/old-seek.txt
for n in collect moments; do
    grep -F 'left: 64' "results/old-$n.txt"
    grep -F 'right: 200' "results/old-$n.txt"
done
git restore crates/bae-aex-runner/src/host.rs crates/bae-aex/src/effect/moments.rs
sed -n '/^mod app {$/,$p' crates/bae-aex-runner/src/stay.rs > measured/loop.rs
grep -F 'pub(super) fn wake()' measured/loop.rs
git restore crates/bae-aex-runner/src/stay.rs
git apply .github/desktop-idle.patch
cat measured/loop.rs >> crates/bae-aex-runner/src/stay.rs
test_case idle-clock bae-aex-runner lib repeated_idle_requests_wait_for_the_normal_timer
