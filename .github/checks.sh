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
sudo apt-get install -yq libasound2-dev libudev-dev pkg-config libwayland-dev libxkbcommon-dev libfontconfig1-dev libfreetype-dev mesa-vulkan-drivers 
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
cp "$R/examples/port_answers.rs" "$RUNNER_TEMP/before-0"
sed -i 's/if !cfg!(windows)/if cfg!(windows)/' "$R/examples/port_answers.rs"
cp "$R/src/aegp/later.rs" "$RUNNER_TEMP/before-1"
sed -i 's/if refcon as usize == 5/if refcon as usize == 999/' "$R/src/aegp/later.rs"
probe=(cargo test --locked -p bae-aex-runner --example port_answers machine_facts_contain_only_defined_values_and_slot_presence)
cancel=(cargo test --locked -p bae-aex-runner --lib frames_nobody_waits_for_come_later)
red probe "${probe[@]}" || lint=1
red cancel "${cancel[@]}" || lint=1
cp "$RUNNER_TEMP/before-0" "$R/examples/port_answers.rs"
cp "$RUNNER_TEMP/before-1" "$R/src/aegp/later.rs"
green probe "${probe[@]}" || lint=1
green cancel "${cancel[@]}" || lint=1
green maskdraw cargo test --locked -p bae-render --features bae-gpu/vulkan --test masks effect_references_combine_in_parade_order_without_cutting_the_layer -- --nocapture || lint=1
grep -F 'red, blue, red' results/maskdraw.txt || lint=1
cargo clippy --locked -p bae-aex-runner --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" || lint=1
python3 .github/touched.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.txt || lint=1
measure_runner later
git apply -R .github/later.patch
measure_runner old
exit "$lint"
