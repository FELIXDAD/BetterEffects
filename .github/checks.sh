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
cp crates/bae-aex/src/catalog.rs "$RUNNER_TEMP/before-0"
sed -i 's/if let Some(reported) = info.version.filter(|v| \*v != desc.version)/if let Some(reported) = info.version.filter(|_| false)/' crates/bae-aex/src/catalog.rs
cp crates/bae-render/src/input.rs "$RUNNER_TEMP/before-1"
sed -i 's/plugin.version.hash(h);/plugin.id.hash(h);/' crates/bae-render/src/input.rs
cp crates/bae-aex-host/src/windows.rs "$RUNNER_TEMP/before-2"
sed -i 's/self.floaters\[1\] \^= tools;/self.floaters[1] ^= true;/' crates/bae-aex-host/src/windows.rs
cp crates/bae-ui/src/dock.rs "$RUNNER_TEMP/before-3"
sed -i 's/!(if tool { tools } else { ordinary })/!ordinary/' crates/bae-ui/src/dock.rs
cp "$R/src/aegp/panels.rs" "$RUNNER_TEMP/before-4"
sed -i 's/\*resume = true;/*resume = false;/' "$R/src/aegp/panels.rs"
reported=(cargo test --locked -p bae-aex --lib reported_build_overrides_the_static_version_in_registered_frame_inputs)
hash=(cargo test --locked -p bae-render --lib disk_frame_content_tracks_the_installed_effect_build)
parity=(cargo test --locked -p bae-aex-host --lib palette_toggles_preserve_tools_parity)
palettes=(cargo test --locked -p bae-ui --lib temporary_palette_visibility_keeps_the_layout_and_distinguishes_tools)
toggle=(cargo test --locked -p bae-aex-runner --lib restoring_palettes_keeps_closed_plugin_panels_closed)
red reported "${reported[@]}" || lint=1
red hash "${hash[@]}" || lint=1
red parity "${parity[@]}" || lint=1
red palettes "${palettes[@]}" || lint=1
red toggle "${toggle[@]}" || lint=1
cp "$RUNNER_TEMP/before-0" crates/bae-aex/src/catalog.rs
cp "$RUNNER_TEMP/before-1" crates/bae-render/src/input.rs
cp "$RUNNER_TEMP/before-2" crates/bae-aex-host/src/windows.rs
cp "$RUNNER_TEMP/before-3" crates/bae-ui/src/dock.rs
cp "$RUNNER_TEMP/before-4" "$R/src/aegp/panels.rs"
green reported "${reported[@]}" || lint=1
green hash "${hash[@]}" || lint=1
green parity "${parity[@]}" || lint=1
green palettes "${palettes[@]}" || lint=1
green toggle "${toggle[@]}" || lint=1

cargo clippy --locked -p bae-aex-runner -p bae-aex-host -p bae-aex -p bae-render -p bae-ui -p bae-ui-motion --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" || lint=1
python3 .github/touched.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.txt || lint=1
measure_runner panelvis
git apply -R .github/panelvis.patch
measure_runner floaters
git apply -R .github/floaters.patch
measure_runner old
exit "$lint"
