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
cp "$R/src/aegp/pictures.rs" "$RUNNER_TEMP/before-0"
sed -i 's/let \[r, g, b, a\] = pixel.map/let [b, g, r, a] = pixel.map/' "$R/src/aegp/pictures.rs"
cp crates/bae-ui-motion/src/display_color.rs "$RUNNER_TEMP/before-1"
sed -i 's/transform?.apply_premultiplied(pixels);/let _ = transform?;/' crates/bae-ui-motion/src/display_color.rs
cp crates/bae-ui-motion/src/tools/mod.rs "$RUNNER_TEMP/before-2"
sed -i 's/tools.set(toolbar_tool(id)?);/let _ = toolbar_tool(id)?;/' crates/bae-ui-motion/src/tools/mod.rs
world=(cargo test --locked -p bae-aex-runner --lib view_transform_preserves_alpha_and_rejects_a_profile_change_between_rows)
color=(cargo test --locked -p bae-ui-motion --lib plugin_worlds_follow_the_viewers_premultiplied_color_conversion)
ambient=(cargo test --locked -p bae-ui-motion --lib commands_query_and_change_the_same_tool_as_the_user)
red world "${world[@]}" || lint=1
red color "${color[@]}" || lint=1
red ambient "${ambient[@]}" || lint=1
cp "$RUNNER_TEMP/before-0" "$R/src/aegp/pictures.rs"
cp "$RUNNER_TEMP/before-1" crates/bae-ui-motion/src/display_color.rs
cp "$RUNNER_TEMP/before-2" crates/bae-ui-motion/src/tools/mod.rs
green world "${world[@]}" || lint=1
green color "${color[@]}" || lint=1
green ambient "${ambient[@]}" || lint=1
green managed cargo test --locked -p bae-ui-motion --lib managed_projects_convert_to_the_display || lint=1
cargo clippy --locked -p bae-aex-runner -p bae-aex-host -p bae-ui-motion --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" || lint=1
python3 .github/touched.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.txt || lint=1
measure_runner ambienttool
git apply -R .github/ambienttool.patch
measure_runner view
git apply -R .github/view.patch
measure_runner old
exit "$lint"
