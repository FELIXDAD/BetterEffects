#!/bin/bash
set -euo pipefail
export AUDIO_CASES="$RUNNER_TEMP/signal"
python3 tools/ci/make.py "$AUDIO_CASES" | tee reports/generated.log
cp "$AUDIO_CASES/cases.json" reports
cargo_cmd=(cargo --config 'profile.dev.package."*".opt-level=0' --config 'profile.dev.package.bae-track.opt-level=0' --config 'profile.test.package.bae-media.opt-level=2')
function restore_clean() {
  git restore --source HEAD --worktree -- crates/bae-media/src/audio.rs crates/bae-media/src/conform.rs
}
trap restore_clean EXIT
cat tools/ci/live.rs >> crates/bae-media/src/conform.rs
git restore --source HEAD~2 --worktree -- crates/bae-media/src/audio.rs
rc=0
"${cargo_cmd[@]}" test --locked -p bae-media --test audio rewinding_a_short_flac -- --nocapture > reports/old.log 2>&1 || rc=$?
tail -12 reports/old.log | cut -c1-160
echo "Baseline rewind exit $rc"
git restore --source HEAD --worktree -- crates/bae-media/src/audio.rs
"${cargo_cmd[@]}" test --locked -p bae-media --test audio -- --test-threads=1 rewinding_a_short_flac flac_without_a_sample_count truncated_flac truncated_wav truncated_aiff
"${cargo_cmd[@]}" test --locked -p bae-media --lib flac_live_and_conformed -- --nocapture 2>&1|tee reports/play.log
