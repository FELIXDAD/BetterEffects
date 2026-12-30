#!/bin/bash
set -euo pipefail
out=results
run() {
  local log=$1
  shift
  "$@" 2>&1 | tee "$out/$log.txt"
}
build() {
  run "$1" cargo build --locked -p bae-aex-runner --bin bae-aex-runner --example polls_abort --example registration_answers --example asks_for_channels --example declares_directx --example scripts_at_start
}
red() {
  local key=$1 pattern=$2
  shift 2
  if run "old-$key" cargo test --locked -p bae-aex-runner "$@" -- --nocapture; then
    echo "$key did not fail"
    return 1
  fi
  grep -q 'test result: FAILED' "$out/old-$key.txt" || return 1
  grep -q "$pattern" "$out/old-$key.txt"
}
if [ "$RUNNER_OS" = Linux ]; then
  sudo apt-get update -q
  sudo apt-get install -yq libasound2-dev libudev-dev pkg-config libwayland-dev libxkbcommon-dev libfontconfig1-dev libfreetype-dev fonts-liberation
  bash .github/ci-linux.sh
  git apply --whitespace=nowarn -R .github/all.patch
  git apply .github/metadata.patch
  build old-build
  ok=0
  red register 'answer AEGP_RegisterTracker 3 0' --test registration_answers || ok=1
  red abort 'unwrap_err' --test suites abort_stops_only_the_unwanted_render || ok=1
  red flags 'PF_OutFlag2_SUPPORTS_DIRECTX_RENDERING' --test declares_directx || ok=1
  red channels 'channels_are_distinguished_per_layer' --test suites channels_are_distinguished_per_layer || ok=1
  red events 'event_answers_follow_the_current_effect_and_tool' --lib event_answers_follow_the_current_effect_and_tool || ok=1
  git apply -R .github/metadata.patch
  git apply --whitespace=nowarn .github/all.patch
  git apply -R .github/old-startup.patch
  git apply -R .github/old-early.patch
  git apply -R .github/old-idle.patch
  red startup 'failed (1)' --test stays a_general_plugin_can_run_scripts_before_its_first_idle || ok=1
  red early 'code: 4' --lib the_comp_is_there_when_it_is_set_up || ok=1
  red idle 'borrowed.get()' --lib idle_scripts_retain_their_utf8_results || ok=1
  git apply .github/old-startup.patch
  git apply .github/old-early.patch
  git apply .github/old-idle.patch
else
  ok=0
  sed -i '/^\[profile.dev.package."\*"\]/{n;s/opt-level = 2/opt-level = 0/;}' Cargo.toml
fi
build new-build
run idle cargo test --locked -p bae-aex-runner --lib -- idle_scripts_retain_their_utf8_results scripts_run_in_commands_that_are_not_of_a_frame --nocapture || ok=1
run startup cargo test --locked -p bae-aex-runner --test stays a_general_plugin_can_run_scripts_before_its_first_idle -- --nocapture || ok=1
run registration cargo test --locked -p bae-aex-runner --test registration_answers -- --nocapture || ok=1
run abort-channels cargo test --locked -p bae-aex-runner --test suites -- abort_stops_only_the_unwanted_render channels_are_distinguished_per_layer --nocapture || ok=1
run flags cargo test --locked -p bae-aex-runner --test declares_directx -- --nocapture || ok=1
run frame cargo test --locked -p bae-aex-host --lib -- frame_regions_have_room_after_them a_frame_nobody_wants_is_given_up_after_the_first_seconds --nocapture || ok=1
run runner cargo test --locked -p bae-aex --lib -- a_cooperative_stop_keeps_the_runner frames_given_up_are_not_crashes --nocapture || ok=1
run measured cargo test --locked -p bae-aex-runner --lib -- interface::what_was_compared_is_there event_answers_follow_the_current_effect_and_tool render_time_suites_are_given the_comp_is_there_when_it_is_set_up --nocapture || ok=1
exit "$ok"
