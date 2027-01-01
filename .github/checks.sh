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
cp "$R/src/aegp/adv_app.rs" "$RUNNER_TEMP/$(basename "$R/src/aegp/adv_app.rs")"
sed -i 's/if super::draws() {/if true {/' "$R/src/aegp/adv_app.rs"
cp "$R/src/aegp/camera.rs" "$RUNNER_TEMP/$(basename "$R/src/aegp/camera.rs")"
sed -i 's/if !super::draws() {/if false {/' "$R/src/aegp/camera.rs"
cp crates/bae-motion/src/camera.rs "$RUNNER_TEMP/$(basename crates/bae-motion/src/camera.rs)"
sed -i 's/if let Some(mm) = self.film_size/if let Some(mm) = None::<f64>/' crates/bae-motion/src/camera.rs
save=(cargo test --locked -p bae-aex-runner --lib save_uses_the_current_project_and_reports_the_host_error)
film=(cargo test --locked -p bae-aex-runner --lib camera_suite_sets_millimeters_and_reads_the_current_project)
axis=(cargo test --locked -p bae-motion --lib film_settings_validate_the_measurement_axis_and_size)
red save "${save[@]}" || lint=1
red film "${film[@]}" || lint=1
red axis "${axis[@]}" || lint=1
cp "$RUNNER_TEMP/$(basename "$R/src/aegp/adv_app.rs")" "$R/src/aegp/adv_app.rs"
cp "$RUNNER_TEMP/$(basename "$R/src/aegp/camera.rs")" "$R/src/aegp/camera.rs"
cp "$RUNNER_TEMP/$(basename crates/bae-motion/src/camera.rs)" crates/bae-motion/src/camera.rs
green save "${save[@]}" || lint=1
green film "${film[@]}" || lint=1
green axis "${axis[@]}" || lint=1

cargo clippy --locked -p bae-aex-runner -p bae-motion -p bae-model -p bae-script -p bae-ui-motion --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" || lint=1
python3 .github/touched.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.txt || lint=1
measure_runner film
git apply -R .github/film.patch
measure_runner save
git apply -R .github/save.patch
measure_runner old
exit "$lint"
