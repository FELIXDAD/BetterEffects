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
ui=crates/bae-ui-motion/src/arbitrary_keys.rs
arb=$R/src/host/arbitrary.rs
for f in "$arb" "$ui";do cp "$f" "$RUNNER_TEMP/$(basename "$f")";done
sed -i 's/if index == 0/if index == 1 || index == 0/' "$arb"
sed -i 's/if !frame.is_finite()/if frame < 0. || !frame.is_finite()/' "$ui"
print_keys=(cargo test --locked -p bae-aex-runner --lib arbitrary_clipboard_converts_whole_columns_and_releases_partial_scans)
clipboard=(cargo test --locked -p bae-ui-motion --lib arbitrary_key_text_keeps_tabs_subframes_and_multiple_columns)
red print "${print_keys[@]}" || lint=1
red clipboard "${clipboard[@]}" || lint=1
for f in "$arb" "$ui"; do cp "$RUNNER_TEMP/$(basename "$f")" "$f"; done
green print "${print_keys[@]}" || lint=1
green clipboard "${clipboard[@]}" || lint=1
cargo clippy --locked -p bae-aex-runner -p bae-aex-host -p bae-aex -p bae-ui-motion --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" || lint=1
python3 .github/touched.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.txt || lint=1
measure_runner arb
git apply -R .github/arb.patch
measure_runner old
exit "$lint"
