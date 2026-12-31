#!/bin/bash
set -euo pipefail
source .github/functions.sh
runner=bae-aex-runner
if [[ "$RUNNER_OS" == Windows ]]; then runner=bae-aex-runner.exe; fi
keep() {
  local name=$1
  mkdir -p "measured/$name"
  run "runner-$name" cargo build --locked --release -p bae-aex-runner --bin bae-aex-runner
  cp "target/release/$runner" "measured/$name/"
  wc -c "measured/$name/$runner" | tee -a results/bytes.txt
}
keep before
change padding
keep padding
delta=$(( $(wc -c < "measured/padding/$runner") - $(wc -c < "measured/before/$runner") ))
printf 'change %d\n' "$delta" | tee -a results/bytes.txt
if (( delta > 30000 )); then echo '::warning::Hold #3498, runner exceeds 30 KB growth'; fi
change early
change startup
change js
crates=(-p bae-aex-runner -p bae-aex-host -p bae-aex -p bae-script)
if [[ "$RUNNER_OS" == Linux ]]; then
  run check cargo check --locked "${crates[@]}" --all-targets
  # The same bounded wait and callback with the original shutdown behavior.
  f=crates/bae-aex/src/effect/scripts.rs
  cp "$f" measured/new-scripts.rs
  sed -i '/_ if closing() => return refused/d' "$f"
  test_case old-quit bae-aex lib startup_scripts_stop_waiting_when_the_ui_is_absent_or_closes
  cp measured/new-scripts.rs "$f"
else
  run clippy cargo clippy --locked "${crates[@]}" -p bae-shell --all-targets --no-deps -- -D warnings
fi
test_case quit bae-aex lib startup_scripts_stop_waiting_when_the_ui_is_absent_or_closes
test_case editor bae-aex-runner lib the_editor_finishes_before_its_sequence_is_packed
if [[ "$RUNNER_OS" == Windows ]]; then
  cases js ""
  build control asks_first
  cp target/debug/examples/asks_first.dll measured/js.dll
fi
# Extra checks stay in this workflow. The release binaries use only the PR code.
p=crates/bae-aex-runner/src/padding.rs
cp "$p" measured/padding.rs
cat .github/overflow.rs .github/trace-extra.rs >> "$p"
test_case overflow bae-aex-runner lib the_65th_origin_and_later_return_515_without_replacing_the_first
grep -F 'callback not provided: First #64' results/overflow.txt
grep -F 'callback not provided: 其他 #0' results/overflow.txt
[[ $(grep -cF 'callback not provided: 其他 #7' results/overflow.txt) -eq 1 ]]
BAE_AEX_TRACE=calls test_case traced bae-aex-runner lib tracing_preserves_the_eighth_extension_across_versions
grep -F 'callback not provided: PF Handle Suite #13' results/traced.txt
cp measured/padding.rs "$p"
cp .github/eighth.rs crates/bae-aex-runner/examples/asks_for_more.rs
cp .github/lasting.rs crates/bae-aex-runner/tests/extension_slots.rs
build more asks_for_more
test_case next bae-aex-runner extension_slots the_last_reserved_slot_keeps_the_next_frame_working
cp .github/asks_for_more.rs crates/bae-aex-runner/examples/asks_for_more.rs
cp .github/extension_slots.rs crates/bae-aex-runner/tests/extension_slots.rs
restore js
restore startup
restore early
restore padding
