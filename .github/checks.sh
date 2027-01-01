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
sudo apt-get update -q
sudo apt-get install -yq libasound2-dev libudev-dev pkg-config libwayland-dev libxkbcommon-dev libfontconfig1-dev libfreetype-dev 
bash .github/linux.sh
red() {
  local name=$1
  shift
  if run_check "old-$name" "$@"; then return 1; fi
  grep -F '0 passed; 1 failed;' "results/old-$name.txt"
}
green() {
  local name=$1
  shift
  run_check "$name" "$@" || return 1
  grep -E '[1-9][0-9]* passed; 0 failed;' "results/$name.txt"
}
lint=0
F=crates/bae-aex/src/sound.rs
cp "$F" "$RUNNER_TEMP/sound.rs"
sed -i 's/comp.mix.as_ref()?.get(&ask.item)/comp.mix.as_ref()?.get(\&None)/' "$F"
sound=(cargo test --locked -p bae-aex --lib a_stale_item_cannot_borrow_the_current_mix_or_silence_a_valid_request)
red stale "${sound[@]}" || lint=1
cp "$RUNNER_TEMP/sound.rs" "$F"
green stale "${sound[@]}" || lint=1
green sibling cargo test --locked -p bae-aex --lib audio_by_item_id_finds_a_sibling_comp_and_unplaced_footage || lint=1
green existing cargo test --locked -p bae-aex --lib a_comp_without_its_sound_is_silent_the_second_time || lint=1
cargo clippy --locked -p bae-aex-runner -p bae-aex --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" || lint=1
python3 .github/touched.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.txt || lint=1

exit "$lint"
