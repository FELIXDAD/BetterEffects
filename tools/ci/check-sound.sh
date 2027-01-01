#!/bin/bash
set -euo pipefail
export AUDIO_CASES="$RUNNER_TEMP/signal"
python3 tools/ci/make.py "$AUDIO_CASES" | tee reports/generated.log
cp "$AUDIO_CASES/cases.json" reports
cargo_cmd=(cargo --config 'profile.dev.package."*".opt-level=0' --config 'profile.dev.package.bae-track.opt-level=0' --config 'profile.test.package.bae-media.opt-level=2')
"${cargo_cmd[@]}" test --locked -p bae-media --test cost import_probe_cost -- --nocapture 2>&1 |tee reports/tail.log
