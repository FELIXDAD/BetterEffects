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
sudo apt-get install -yq libasound2-dev libudev-dev pkg-config libwayland-dev libxkbcommon-dev libfontconfig1-dev libfreetype-dev pocl-opencl-icd ocl-icd-libopencl1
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
export BAE_TEST_OPENCL_CPU=1 POCL_MAX_PTHREAD_COUNT=2
cp "$R/src/gpu.rs" "$RUNNER_TEMP/actual"
sed -i 's/current.or_else(|| offered(false).next())/current.or_else(usual)/;s/info.command_queuePV = cl.queue;/info.command_queuePV = std::ptr::null_mut();/' "$R/src/gpu.rs"
enum=(cargo test --locked -p bae-aex-runner --lib enumerate_opencl_before_gpu_device_setup -- --ignored)
red enum "${enum[@]}" || lint=1
cp "$RUNNER_TEMP/actual" "$R/src/gpu.rs"
green enum "${enum[@]}" || lint=1
green copy cargo test --locked -p bae-aex-runner --lib opencl_world_is_writable_by_an_external_queue_client -- --ignored || lint=1
green version cargo test --locked -p bae-aex-runner --lib opencl_versions_match_the_ae_26_minimum || lint=1
run_check example cargo build --locked -p bae-aex-runner --example device_answers || lint=1
cargo clippy --locked -p bae-aex-runner -p bae-aex-host --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" || lint=1
python3 .github/touched.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.txt || lint=1
measure_runner device
git apply -R .github/device.patch
measure_runner opencl
git apply -R .github/opencl.patch
sed -i 's/match \&self.backend {/match self.backend {/' "$R/src/gpu.rs"
measure_runner old
exit "$lint"
