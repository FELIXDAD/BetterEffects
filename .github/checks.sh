#!/bin/bash
set -euo pipefail
export XDG_RUNTIME_DIR="$RUNNER_TEMP/desktop"
mkdir -p "$XDG_RUNTIME_DIR" results
chmod 700 "$XDG_RUNTIME_DIR"
R=crates/bae-aex-runner
all=(-p bae-aex-runner -p bae-aex-host -p bae-aex -p bae-model -p bae-render -p bae-motion -p bae-interop-ae -p bae-script -p bae-ui -p bae-ui-motion)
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
  run_check "$name" cargo test --locked "$@" --test-threads=1 || return 1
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
lint=0
probe=(-p bae-aex-runner --lib -- only_a_control_requesting_async_frames_gets_a_second_draw screen_sample_needs_a_point_and_clears_an_unavailable_colour)
git apply -R .github/eye.patch
git apply -R .github/draw.patch
red 2 editor "${probe[@]}"
git apply .github/draw.patch
git apply .github/eye.patch
green 6 editor "${probe[@]}" deferred_item_requests_keep_their_time_and_purpose a_control_samples_a_pixel_at_its_global_position obsolete_mac_resource_queries_match_the_measured_refusal frames_nobody_waits_for_come_later || lint=1
green 1 host -p bae-aex --lib -- only_the_asking_panel_can_supply_a_window_pixel || lint=1
green 1 ui -p bae-ui-motion --lib -- screen_sample_uses_the_window_origin_and_display_scale || lint=1
green 1 scale -p bae-ui --lib -- screenshot_pixels_are_sampled_in_physical_pixels || lint=1
run_check suites cargo test --locked -p bae-aex-runner --lib interface::list -- --ignored --nocapture
python3 "$R/gen/interface.py" ~/.cargo/registry/src/*/after-effects-sys-0.4.0 results/suites.txt
python3 "$R/gen/table.py" > results/table.txt
doc=docs/reference/ae/plugin-interface.tsv
pattern=$'\t(il|depthL|motion_dB|comp_ui_width|comp_ui_height|layer_ui_width|layer_ui_height|evt_in_flags|horiz_offset|my_version|PF_OutFlag2_CUSTOM_UI_ASYNC_MANAGER|PF_GetColorAtGlobalPoint|PF_PlatData_RES_REFNUM|PF_PlatData_SP_PLUG_REF|flat_sdata_size|PF_Param_CUSTOM|PF_Cmd_TRANSLATE_PARAMS_TO_PREFS|prefsPC|prefs_sizeLu|platformPV|offscreen_opengl_devicePV|offscreen_opengl_contextPV|app|what_fpu|mask0|fcd_table|fcm_table|preview_ui_width|preview_ui_height|value_str|value_desc|exponent|useExponent|DirectX 12|OpenCL)\t'
diff <(git show "HEAD:$doc" | grep -E "$pattern") <(grep -E "$pattern" "$doc") | tee results/table-diff.txt || lint=1
grep -E "$pattern" "$doc" | tee -a results/table.txt
cargo clippy --locked "${all[@]}" --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" || lint=1
python3 .github/touched.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.txt || lint=1
git apply -R .github/eye.patch
git apply -R .github/draw.patch
runner_size baseline
git apply .github/draw.patch
runner_size draw
git apply .github/eye.patch
runner_size eye
exit "$lint"
