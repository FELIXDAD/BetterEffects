#!/bin/bash
set -euo pipefail
export XDG_RUNTIME_DIR="$RUNNER_TEMP/desktop"
mkdir -p "$XDG_RUNTIME_DIR" results
chmod 700 "$XDG_RUNTIME_DIR"
R=crates/bae-aex-runner
run_check() {
  local name=$1
  shift
  "$@" 2>&1 | tee "results/$name.txt"
}
compile_probe() {
  run_check "build-$1" cargo build --locked -p bae-aex-runner --bin bae-aex-runner --example tracker_answers --example monitor_answers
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
suite=("$R/src/aegp/monitor.rs" crates/bae-track/src/worker.rs crates/bae-model/src/schema.rs)
for f in "${suite[@]}"; do cp "$f" "$RUNNER_TEMP/$(basename "$f")"; done
sed -i 's/AEGP_GetJobItemFrameThumbnail: Some(thumbnail)/AEGP_GetJobItemFrameThumbnail: missing!(AEGP_RenderQueueMonitorSuite1.AEGP_GetJobItemFrameThumbnail)/' "${suite[0]}"
sed -i 's/if external { score } else { percent }/percent/' "${suite[1]}"
sed -i '/string("tracker_plugin"),/d' "${suite[2]}"
compile_probe red
thumb=(cargo test --locked -p bae-aex-runner --test stays a_queue_listener_stays_without_an_idle_hook -- --nocapture)
score=(cargo test --locked -p bae-track --lib external_tracker_accuracy_is_the_observed_key_value)
save=(cargo test --locked -p bae-motion --test tracker the_tracker_plugin_is_a_per_track_undoable_option)
red monitor "${thumb[@]}"
red score "${score[@]}"
red save "${save[@]}"
for f in "${suite[@]}"; do cp "$RUNNER_TEMP/$(basename "$f")" "$f"; done
green monitor "${thumb[@]}" || lint=1
green score "${score[@]}" || lint=1
green save "${save[@]}" || lint=1
green scope cargo test --locked -p bae-aex-runner --lib -- only_consecutive_updates_of_the_same_job_are_coalesced thumbnails_are_scoped_to_the_current_frame_and_can_be_queried_without_copying || lint=1
green runner cargo test --locked -p bae-aex-runner --test stays point_tracker_does_not_need_an_idle || lint=1
green host cargo test --locked -p bae-aex --lib those_that_ask_for_idle_time_are_started || lint=1
green pixels cargo test --locked -p bae-render --lib preview_reads_the_output_rows_and_clamps_float_channels || lint=1
green ui cargo test --locked -p bae-ui-motion --lib -- an_unavailable_point_tracker_does_not_change_to_the_builtin tracker_pixels_are_premultiplied_once || lint=1
run_check suites cargo test --locked -p bae-aex-runner --lib interface::list -- --ignored --nocapture
python3 "$R/gen/interface.py" ~/.cargo/registry/src/*/after-effects-sys-0.4.0 results/suites.txt
python3 "$R/gen/table.py" >results/table.txt
grep -E 'Tracker (Utility )?Suite|RenderQueue Monitor Suite|AEGP_RegisterTracker' docs/reference/ae/plugin-interface.tsv >results/joined.tsv
cargo clippy --locked -p bae-aex-runner -p bae-aex-host -p bae-aex -p bae-track -p bae-model -p bae-ui-motion -p bae-render -p bae-motion --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" || lint=1
python3 .github/touched.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.txt || lint=1
git apply -R .github/thumb.patch
git apply -R .github/analyze.patch
measure_runner old
git apply .github/analyze.patch
measure_runner select
git apply .github/thumb.patch
measure_runner thumbnail
exit "$lint"
