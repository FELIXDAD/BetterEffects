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
cp "$R/examples/frame_answers.rs" "$RUNNER_TEMP/before-0"
sed -i 's/bytes.chunks(stride)/bytes.chunks(4)/' "$R/examples/frame_answers.rs"
cp "$R/src/aegp/render.rs" "$RUNNER_TEMP/before-1"
sed -i 's/let full = factor > 1/let full = factor > 4000/' "$R/src/aegp/render.rs"
cp crates/bae-render/src/graph.rs "$RUNNER_TEMP/before-2"
sed -i 's/let scale = if target.full/let scale = if !target.full/' crates/bae-render/src/graph.rs
cp "$R/src/aegp/pictures.rs" "$RUNNER_TEMP/before-3"
sed -i 's/if x == y || self.size/if x != y || self.size/;s/self.settings(),/Settings::Layer(None),/;s/editor.preview(at, every.max(1) as u32, Some(view))/editor.preview(at, every.max(1) as u32, None)/' "$R/src/aegp/pictures.rs"
cp crates/bae-script/src/project_services.js "$RUNNER_TEMP/before-4"
sed -i 's/return host("beginFrame", args);/return 0;/' crates/bae-script/src/project_services.js
cp crates/bae-aex/src/sound.rs "$RUNNER_TEMP/before-5"
sed -i 's/(a.param, a.item, a.duration/(a.param, a.duration/' crates/bae-aex/src/sound.rs
cp crates/bae-render/src/eval.rs "$RUNNER_TEMP/before-6"
sed -i 's/let comp = item.is_a(.*;/let comp = false;/' crates/bae-render/src/eval.rs
cp "$R/src/host/events.rs" "$RUNNER_TEMP/before-7"
sed -i 's/editor.context.mark(dialog.disabled);/editor.context.mark(false);/' "$R/src/host/events.rs"
cp "$R/src/aegp/adv_app/focus.rs" "$RUNNER_TEMP/before-8"
sed -i 's/let visible = desktop::host().is_some();/let visible = desktop::host().is_some(); if !visible { return none(); }/' "$R/src/aegp/adv_app/focus.rs"
cp crates/bae-aex-host/src/ipc.rs "$RUNNER_TEMP/before-9"
sed -i 's/let layers = match at {/let layers = match None::<f64> {/' crates/bae-aex-host/src/ipc.rs
frameprobe=(cargo test --locked -p bae-aex-runner --example frame_answers the_line_chart_reads_argb_once_per_row_and_skips_padding)
full=(cargo test --locked -p bae-aex-runner --lib a_full_checkout_cannot_reuse_the_half_preview_of_the_same_layer)
fullgpu=(cargo test --locked -p bae-render --features bae-gpu/vulkan --test effect_inputs the_checkout_can_receive_all_texels_while_the_viewer_is_at_half_size -- --nocapture)
grid=(cargo test --locked -p bae-aex-runner --lib asymmetric_item_grids_preserve_the_other_axis_and_alpha)
bridge=(cargo test --locked -p bae-ui-motion --lib a_layer_request_survives_the_script_that_started_it)
guide=(cargo test --locked -p bae-aex-runner --lib background_items_preserve_both_switches_without_limiting_effects)
intown=(cargo test --locked -p bae-aex-runner --lib the_current_item_receives_view_switches_and_its_own_region)
audio=(cargo test --locked -p bae-aex --lib two_items_with_identical_audio_ranges_are_different_requests)
sibling=(cargo test --locked -p bae-aex --lib audio_by_item_id_finds_a_sibling_comp_and_unplaced_footage)
disabled=(cargo test --locked -p bae-aex-runner --lib disabled_context_survives_another_panel_but_not_its_close)
focus=(cargo test --locked -p bae-aex-runner --lib a_hidden_or_reentrant_editor_cannot_take_the_outer_focus_slot)
exrat=(cargo test --locked -p bae-aex-host --lib an_exr_checkout_uses_only_the_requested_evaluated_moment)
red frameprobe "${frameprobe[@]}" || lint=1
red full "${full[@]}" || lint=1
red fullgpu "${fullgpu[@]}" || lint=1
red grid "${grid[@]}" || lint=1
red bridge "${bridge[@]}" || lint=1
red guide "${guide[@]}" || lint=1
red intown "${intown[@]}" || lint=1
red audio "${audio[@]}" || lint=1
red sibling "${sibling[@]}" || lint=1
red disabled "${disabled[@]}" || lint=1
red focus "${focus[@]}" || lint=1
red exrat "${exrat[@]}" || lint=1
cp "$RUNNER_TEMP/before-0" "$R/examples/frame_answers.rs"
cp "$RUNNER_TEMP/before-1" "$R/src/aegp/render.rs"
cp "$RUNNER_TEMP/before-2" crates/bae-render/src/graph.rs
cp "$RUNNER_TEMP/before-3" "$R/src/aegp/pictures.rs"
cp "$RUNNER_TEMP/before-4" crates/bae-script/src/project_services.js
cp "$RUNNER_TEMP/before-5" crates/bae-aex/src/sound.rs
cp "$RUNNER_TEMP/before-6" crates/bae-render/src/eval.rs
cp "$RUNNER_TEMP/before-7" "$R/src/host/events.rs"
cp "$RUNNER_TEMP/before-8" "$R/src/aegp/adv_app/focus.rs"
cp "$RUNNER_TEMP/before-9" crates/bae-aex-host/src/ipc.rs
green frameprobe "${frameprobe[@]}" || lint=1
green full "${full[@]}" || lint=1
green fullgpu "${fullgpu[@]}" || lint=1
green grid "${grid[@]}" || lint=1
green bridge "${bridge[@]}" || lint=1
green guide "${guide[@]}" || lint=1
green intown "${intown[@]}" || lint=1
green audio "${audio[@]}" || lint=1
green sibling "${sibling[@]}" || lint=1
green disabled "${disabled[@]}" || lint=1
green focus "${focus[@]}" || lint=1
green exrat "${exrat[@]}" || lint=1
grep -F 'full checkout 64x32' results/fullgpu.txt || lint=1
green recorded cargo test --locked -p bae-aex-runner --lib interface::what_was_compared_is_there || lint=1
if green suites cargo test --locked -p bae-aex-runner --lib interface::list -- --ignored --nocapture; then
  root=$(find "$HOME/.cargo/registry/src" -name 'after-effects-sys-0.4.0' -type d -print -quit)
  if run_check interface python3 "$R/gen/interface.py" "$root" results/suites.txt && run_check inventory python3 "$R/gen/table.py"; then
    cp docs/reference/ae/plugin-interface.tsv results/plugin-interface.tsv
    cp target/aex-interface-bae.tsv results/aex-interface-bae.tsv
  else lint=1; fi
else lint=1; fi
cargo clippy --locked -p bae-aex-runner -p bae-aex-host -p bae-aex -p bae-render -p bae-ui-motion -p bae-script -p bae-media -p bae-ipc --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" || lint=1
python3 .github/touched.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.txt || lint=1
measure_runner channelat
git apply -R .github/channelat.patch
measure_runner front
git apply -R .github/front.patch
measure_runner contextstate
git apply -R .github/contextstate.patch
measure_runner othermix
git apply -R .github/othermix.patch
measure_runner editgrid
git apply -R .github/editgrid.patch
measure_runner askgrid
git apply -R .github/askgrid.patch
measure_runner required
git apply -R .github/required.patch
measure_runner itemgrid
git apply -R .github/itemgrid.patch
measure_runner fullgrid
git apply -R .github/fullgrid.patch
measure_runner old
exit "$lint"
