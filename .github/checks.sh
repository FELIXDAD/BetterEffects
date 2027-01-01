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
cp "$R/src/host/events.rs" "$RUNNER_TEMP/$(basename "$R/src/host/events.rs")"
sed -i 's/extra.effect_win.horiz_offset = inset;/extra.effect_win.horiz_offset = 0;/' "$R/src/host/events.rs"
cp "$R/src/aegp/pictures.rs" "$RUNNER_TEMP/$(basename "$R/src/aegp/pictures.rs")"
sed -i 's/\*plays = 1;/*plays = 0;/' "$R/src/aegp/pictures.rs"
cp crates/bae-ui-motion/src/session.rs "$RUNNER_TEMP/$(basename crates/bae-ui-motion/src/session.rs)"
sed -i 's/self.time(comp).as_seconds()/self.indicator(comp).as_seconds()/' crates/bae-ui-motion/src/session.rs
cp "$R/src/host.rs" "$RUNNER_TEMP/$(basename "$R/src/host.rs")"
sed -i 's/\.then_some(bae_aex_host::windows::Panel::Refresh)/.then_some(bae_aex_host::windows::Panel::Refresh).filter(|_| false)/' "$R/src/host.rs"
cp crates/bae-aex-host/src/windows.rs "$RUNNER_TEMP/$(basename crates/bae-aex-host/src/windows.rs)"
sed -i 's/Panel::Refresh => self.refresh = true/Panel::Refresh => self.refresh = false/' crates/bae-aex-host/src/windows.rs
hidden=(cargo test --locked -p bae-aex-runner --lib clipped_controls_finish_input_with_a_title_and_without_painting)
play=(cargo test --locked -p bae-aex-runner --lib playback_reports_the_preview_frame_only_for_the_view_that_plays)
preview=(cargo test --locked -p bae-ui-motion --lib plugin_playback_reads_the_picture_not_the_indicator)
rerender=(cargo test --locked -p bae-aex-runner --lib only_frame_commands_send_panel_refreshes_without_dialog_results)
coalesce=(cargo test --locked -p bae-aex-host --lib refresh_coalesces_without_clearing_an_info_message)
red hidden "${hidden[@]}" || lint=1
red play "${play[@]}" || lint=1
red preview "${preview[@]}" || lint=1
red rerender "${rerender[@]}" || lint=1
red coalesce "${coalesce[@]}" || lint=1
cp "$RUNNER_TEMP/$(basename "$R/src/host/events.rs")" "$R/src/host/events.rs"
cp "$RUNNER_TEMP/$(basename "$R/src/aegp/pictures.rs")" "$R/src/aegp/pictures.rs"
cp "$RUNNER_TEMP/$(basename crates/bae-ui-motion/src/session.rs)" crates/bae-ui-motion/src/session.rs
cp "$RUNNER_TEMP/$(basename "$R/src/host.rs")" "$R/src/host.rs"
cp "$RUNNER_TEMP/$(basename crates/bae-aex-host/src/windows.rs)" crates/bae-aex-host/src/windows.rs
green hidden "${hidden[@]}" || lint=1
green play "${play[@]}" || lint=1
green preview "${preview[@]}" || lint=1
green rerender "${rerender[@]}" || lint=1
green coalesce "${coalesce[@]}" || lint=1

cargo clippy --locked -p bae-aex-runner -p bae-aex-host -p bae-ui-motion -p bae --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" || lint=1
python3 .github/touched.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.txt || lint=1
measure_runner refresh
git apply -R .github/refresh.patch
measure_runner playback
git apply -R .github/playback.patch
measure_runner eventflags
git apply -R .github/eventflags.patch
measure_runner old
exit "$lint"
