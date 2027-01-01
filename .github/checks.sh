#!/bin/bash
set -euo pipefail
export XDG_RUNTIME_DIR="$RUNNER_TEMP/desktop"
mkdir -p "$XDG_RUNTIME_DIR" results
chmod 700 "$XDG_RUNTIME_DIR"
R=crates/bae-aex-runner
run_check() {
  local name=$1
  shift
  "$@" > "results/$name.txt" 2>&1 || { tail -45 "results/$name.txt"; return 1; }
  tail -4 "results/$name.txt"
}
compile_probe() {
  run_check "build-$1" cargo build --locked -p bae-aex-runner --bin bae-aex-runner --example tracker_answers
}
measure_runner() {
  run_check "release-$1" cargo build --locked --release -p bae-aex-runner --bin bae-aex-runner
  echo "$1 $(wc -c < target/release/bae-aex-runner)" | tee -a results/bytes.txt
}
sudo apt-get update -q
sudo apt-get install -yq libasound2-dev libudev-dev pkg-config libwayland-dev libxkbcommon-dev libfontconfig1-dev libfreetype-dev
bash .github/linux.sh
red() {
  local name=$1
  shift
  if run_check "old-$name" "$@"; then exit 1; fi
  grep -F '0 passed; 1 failed;' "results/old-$name.txt"
}
green() {
  local name=$1
  shift
  run_check "$name" "$@" || return 1
  grep -E '[1-9][0-9]* passed; 0 failed;' "results/$name.txt"
}
lint=0
worker=crates/bae-track/src/worker.rs
ui=crates/bae-ui-motion/src/tracker/plugin.rs
aep=crates/bae-interop-ae/src/aep/trackers.rs
for f in "$R/src/aegp/tracker.rs" "$worker" "$ui" "$aep";do cp "$f" "$RUNNER_TEMP/$(basename "$f")";done
sed -i 's/let code = create(session.instance, flat,/let code = create(session.instance, ptr::null_mut(),/' "$R/src/aegp/tracker.rs"
sed -i 's/let half = size \* 0.5;/let center = center.round(); let half = size * 0.5;/' "$worker"
sed -i 's/if field == 0 || height == 1/if true || height == 1/' "$ui"
sed -i 's/if !plug_in.is_empty() \&\& plug_in != PLUG_IN {/if false \&\& plug_in != PLUG_IN {/' "$aep"
compile_probe red
options=(cargo test --locked -p bae-aex-runner --test stays tracker_options_survive_two_independent_runners)
aep_test=(cargo test --locked -p bae-interop-ae --test import third_party_tracker_bytes_round_trip_without_the_plugin_installed)
fields=(cargo test --locked -p bae-ui-motion --lib external_tracker_fields_use_matching_rows_at_both_edges)
bounds=(cargo test --locked -p bae-track --lib external_tracker_regions_retain_fractional_edges)
for test in options aep_test fields bounds; do
  declare -n call=$test
  red "$test" "${call[@]}" || lint=1
done
for f in "$R/src/aegp/tracker.rs" "$worker" "$ui" "$aep"; do cp "$RUNNER_TEMP/$(basename "$f")" "$f"; done
for test in options aep_test fields bounds; do
  declare -n call=$test
  green "$test" "${call[@]}" || lint=1
done
green cropped cargo test --locked -p bae-aex-runner --test stays tracker_preserves_fractional_bounds_and_ignores_disabled_points || lint=1
green command cargo test --locked -p bae-motion --test tracker -- changing_the_tracker_clears_its_private_state_in_one_undo_step disabled_external_points_receive_no_keyframes || lint=1
cargo clippy --locked -p bae-aex-runner -p bae-aex-host -p bae-aex -p bae-model -p bae-motion -p bae-track -p bae-interop-ae -p bae-ui-motion --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" || lint=1
python3 .github/touched.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.txt || lint=1
measure_runner options
git apply -R .github/options.patch
measure_runner old
exit "$lint"
