#!/bin/bash
set -euo pipefail
export XDG_RUNTIME_DIR="$RUNNER_TEMP/desktop"
mkdir -p "$XDG_RUNTIME_DIR" results
chmod 700 "$XDG_RUNTIME_DIR"
R=crates/bae-aex-runner
all=(-p bae-aex-runner -p bae-aex-host -p bae-aex -p bae-model -p bae-render -p bae-motion -p bae-interop-ae -p bae-script)
run_check() {
  local name=$1
  shift
  "$@" 2>&1 | tee "results/$name.txt"
}
red() {
  local expected=$1 name=$2
  shift 2
  if run_check "old-$name" cargo test --locked "$@" --test-threads=1; then exit 1; fi
  grep -F "$expected failed;" "results/old-$name.txt"
}
green() {
  local expected=$1 name=$2
  shift 2
  run_check "$name" cargo test --locked "$@" --test-threads=1
  grep -F "$expected passed; 0 failed;" "results/$name.txt"
}
runner_size() {
  run_check "release-$1" cargo build --locked --release -p bae-aex-runner --bin bae-aex-runner
  echo "$1 $(wc -c < target/release/bae-aex-runner)" | tee -a results/bytes.txt
}
cargo fmt "${all[@]}" --check
sudo apt-get update -q
sudo apt-get install -yq libasound2-dev libudev-dev pkg-config libwayland-dev libxkbcommon-dev libfontconfig1-dev libfreetype-dev
bash .github/linux.sh
cat .github/metadata.rs >> crates/bae-render/src/eval.rs
probe=(-p bae-aex-runner --lib -- footage_interpretation_reports_source_fields_and_pixel_depth a_handle_is_where_the_layer_is_seen a_plugin_draws_its_control_and_follows_the_pointer global_setup_reports_the_running_effect_version)
project=(-p bae-interop-ae --test import -- footage_keeps_the_pixel_depth_recorded_in_the_project)
major=(-p bae-aex-host --lib -- large_major_versions_sort_above_seven)
git apply -R .github/{source,context,version}.patch
red 4 runner "${probe[@]}"
red 1 project "${project[@]}"
red 1 major "${major[@]}"
green 1 old-cost -p bae-render --lib -- time_footage_facts --nocapture
git apply .github/{source,context,version}.patch
green 4 runner "${probe[@]}"
green 2 project "${project[@]}" settings_of_ae_go_both_ways
green 2 major "${major[@]}" a_mac_bundle_pipl_describes_the_effect
green 1 cost -p bae-render --lib -- time_footage_facts --nocapture
green 3 catalog -p bae-aex --lib -- announced_versions_compete_with_static_copies_in_order another_copy_is_used_where_one_does_not_start a_file_that_says_itself_what_it_is_is_asked_once
run_check suites cargo test --locked -p bae-aex-runner --lib interface::list -- --ignored --nocapture
python3 "$R/gen/interface.py" ~/.cargo/registry/src/*/after-effects-sys-0.4.0 results/suites.txt
python3 "$R/gen/table.py" > results/table.txt
doc=docs/reference/ae/plugin-interface.tsv
pattern=$'\t(il|depthL|motion_dB|comp_ui_width|comp_ui_height|layer_ui_width|layer_ui_height|evt_in_flags|horiz_offset|my_version)\t'
diff <(git show "HEAD:$doc" | grep -E "$pattern") <(grep -E "$pattern" "$doc")
grep -E "$pattern" "$doc" | tee -a results/table.txt
lint=0
cargo clippy --locked "${all[@]}" --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" || lint=1
python3 .github/touched.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.txt || lint=1
git apply -R .github/{source,context,version}.patch
runner_size baseline
for group in source context version; do
  git apply ".github/$group.patch"
  runner_size "$group"
done
exit "$lint"
