#!/bin/bash
set -euo pipefail
source .github/functions.sh
export BAE_HOME="$(cygpath -aw "$RUNNER_TEMP/empty-idle")"
mkdir -p "$RUNNER_TEMP/empty-idle"
git diff --exit-code HEAD -- apps crates
git apply .github/desktop-idle.patch
build stays stays
test_case idle-once bae-aex-runner stays a_command_can_request_idle_while_bae_is_in_background
test_case idle-rate bae-aex-runner stays an_idle_hook_requesting_itself_stays_at_the_timer_rate
run idle-clippy cargo clippy --locked -p bae-aex-host -p bae-aex-runner --no-deps --all-targets -- -D warnings
run idle-size cargo build --locked --release -p bae-aex-runner --bin bae-aex-runner
wc -c measured/before/bae-aex-runner.exe target/release/bae-aex-runner.exe | tee results/idle-bytes.txt
git apply -R .github/desktop-idle.patch
git diff --exit-code HEAD -- apps crates
