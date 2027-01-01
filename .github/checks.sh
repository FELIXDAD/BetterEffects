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
  run_check "build-$1" cargo build --locked -p bae-aex-runner --bin bae-aex-runner --example monitor_answers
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
cp crates/bae-aex-host/src/windows.rs "$RUNNER_TEMP/before-0"
sed -i 's/WORKSPACE.get()?(path, effect, name, toggle)/WORKSPACE.get()?(path, effect + 1, name, toggle)/' crates/bae-aex-host/src/windows.rs
cp "$R/src/aegp/later/draw.rs" "$RUNNER_TEMP/before-1"
sed -i 's/if begin {/if !begin \&\& begin {/' "$R/src/aegp/later/draw.rs"
cp crates/bae-ui-motion/src/script_services/frame_jobs.rs "$RUNNER_TEMP/before-2"
sed -i 's/if wait {/if wait { return Ok(None); } if wait {/' crates/bae-ui-motion/src/script_services/frame_jobs.rs
panels=(cargo test --locked -p bae-aex-host --lib workspace_routes_have_no_caller_selected_plugin_or_process)
draw=(cargo test --locked -p bae-aex-runner --lib the_first_checkout_starts_one_job_before_the_control_returns)
collect=(cargo test --locked -p bae-ui-motion --lib the_redraw_can_collect_its_pending_picture_without_polling)
red panels "${panels[@]}" || lint=1
red draw "${draw[@]}" || lint=1
red collect "${collect[@]}" || lint=1
cp "$RUNNER_TEMP/before-0" crates/bae-aex-host/src/windows.rs
cp "$RUNNER_TEMP/before-1" "$R/src/aegp/later/draw.rs"
cp "$RUNNER_TEMP/before-2" crates/bae-ui-motion/src/script_services/frame_jobs.rs
green panels "${panels[@]}" || lint=1
green draw "${draw[@]}" || lint=1
green collect "${collect[@]}" || lint=1

cargo clippy --locked -p bae-aex-runner -p bae-ui-motion -p bae-script -p bae-aex-host -p bae-aex --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" || lint=1
python3 .github/touched.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.txt || lint=1
measure_runner drawjobs
git apply -R .github/drawjobs.patch
measure_runner panevent
git apply -R .github/panevent.patch
measure_runner old
exit "$lint"
