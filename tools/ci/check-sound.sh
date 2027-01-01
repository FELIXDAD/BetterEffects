#!/bin/bash
set -euo pipefail
export AUDIO_CASES="$RUNNER_TEMP/signal"
python3 tools/ci/make.py "$AUDIO_CASES" | tee reports/generated.log
cp "$AUDIO_CASES/cases.json" reports
cargo_cmd=(cargo --config 'profile.dev.package."*".opt-level=0' --config 'profile.dev.package.bae-track.opt-level=0' --config 'profile.test.package.bae-media.opt-level=2')
function run_sound_tests() {
  set +e
  {
    echo "checking $1"
    result=0
    "$@" || result=$?
    exit "$result"
  } 2>&1 | tee "reports/$phase.log"
  n=$?
  set -e
  return "$n"
}
function sound_suite() {
  local error=0
  "${cargo_cmd[@]}" test --locked -p bae-media --test audio -- --nocapture --test-threads=1 flac_without_a_sample_count an_mp3_without_a_length truncated_mp3 truncated_flac || error=$?
  "${cargo_cmd[@]}" test --locked --no-fail-fast -p bae-media -p bae-ui-motion --lib -- --nocapture --test-threads=1 flac_live_and_conformed flac_matrix audio_assistant_creates || error=$?
  return "$error"
}
function restore_clean() {
  git restore --source HEAD --worktree -- crates/bae-media/src/audio.rs crates/bae-ui-motion/src/tests.rs crates/bae-media/src/conform.rs
}
trap restore_clean EXIT
cat tools/ci/matrix.rs >> crates/bae-ui-motion/src/tests.rs
cat tools/ci/live.rs >> crates/bae-media/src/conform.rs
if [[ "$GITHUB_REF_NAME" == *linux1 ]]; then
  git restore --source HEAD~2 --worktree -- crates/bae-media/src/audio.rs
  phase=old
  rc=0
  run_sound_tests sound_suite || rc=$?
  echo "Baseline exit $rc"
  git restore --source HEAD --worktree -- crates/bae-media/src/audio.rs
fi
phase=new
run_sound_tests sound_suite
if [[ -f reports/old.log ]]; then
  grep -q 'flac_without_a_sample_count_includes_the_short_last_block.*FAILED\|^    flac_without_a_sample_count_includes_the_short_last_block' reports/old.log
fi
