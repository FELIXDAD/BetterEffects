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
  run_check "build-$1" cargo build --locked -p bae-aex-runner --bin bae-aex-runner --example tracker_answers
}
measure_runner() {
  run_check "release-$1" cargo build --locked --release -p bae-aex-runner --bin bae-aex-runner
  echo "$1 $(wc -c < target/release/bae-aex-runner)" | tee -a results/bytes.txt
}
cargo fmt -p bae-aex-runner --check
sudo apt-get update -q
sudo apt-get install -yq libasound2-dev libudev-dev pkg-config libwayland-dev libxkbcommon-dev libfontconfig1-dev libfreetype-dev
bash .github/linux.sh
test_command=(cargo test --locked -p bae-aex-runner --test stays a_tracker_cannot_register_without_a_host_to_run_it -- --nocapture)
git apply -R .github/tracker.patch
compile_probe old
if run_check old "${test_command[@]}"; then echo 'The unmodified runner should accept this table'; exit 1; fi
grep -F 'test result: FAILED' results/old.txt
grep -F $'AEGP_RegisterTracker\tv1\tstart\t0' results/old.txt
git apply .github/tracker.patch
compile_probe new
run_check new "${test_command[@]}"
grep -F '1 passed' results/new.txt
run_check parameter cargo test --locked -p bae-aex-runner --lib -- an_absent_tracker_table_is_a_parameter_error interface::what_was_compared_is_there --test-threads=1
grep -F '2 passed' results/parameter.txt
run_check suites cargo test --locked -p bae-aex-runner --lib interface::list -- --ignored --nocapture
python3 "$R/gen/interface.py" ~/.cargo/registry/src/*/after-effects-sys-0.4.0 results/suites.txt
python3 "$R/gen/table.py" > results/table.txt
doc=docs/reference/ae/plugin-interface.tsv
diff <(git show "HEAD:$doc" | grep -F $'\tAEGP_RegisterTracker\t') <(grep -F $'\tAEGP_RegisterTracker\t' "$doc")
grep 'AEGP_RegisterTracker' "$doc" | tee -a results/table.txt
lint=0
cargo clippy --locked -p bae-aex-runner --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" || lint=1
python3 .github/touched.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.txt || lint=1
git apply -R .github/tracker.patch
measure_runner old
git apply .github/tracker.patch
measure_runner new
exit "$lint"
