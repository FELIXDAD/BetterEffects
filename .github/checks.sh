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
cp "$R/src/aegp/camera.rs" "$RUNNER_TEMP/before-0"
sed -i 's/frame.slot(layer_id)?.facts.as_ref()?.film/None::<(u8, f64)>/' "$R/src/aegp/camera.rs"
cp "$R/src/aegp/menus.rs" "$RUNNER_TEMP/before-1"
sed -i 's/    !MENU_HOOKS/    MENU_HOOKS/' "$R/src/aegp/menus.rs"
cp crates/bae-aex-host/src/stay.rs "$RUNNER_TEMP/before-2"
sed -i 's/ || self.menu_updates == Some(true)//' crates/bae-aex-host/src/stay.rs
cp "$R/src/aegp/profiles.rs" "$RUNNER_TEMP/before-3"
sed -i 's/filter(|_| !ocio)/filter(|_| true)/' "$R/src/aegp/profiles.rs"
filmframe=(cargo test --locked -p bae-aex-runner --lib a_reused_layer_id_reads_the_film_of_this_project_only)
registered=(cargo test --locked -p bae-aex-runner --lib registering_an_update_hook_keeps_the_menu_owner_available)
dynamic=(cargo test --locked -p bae-aex --lib only_a_dynamic_menu_needs_its_owner_before_the_first_command)
profile=(cargo test --locked -p bae-aex-runner --lib ocio_working_profile_takes_precedence_over_the_comp_icc_snapshot)
red filmframe "${filmframe[@]}" || lint=1
red registered "${registered[@]}" || lint=1
red dynamic "${dynamic[@]}" || lint=1
red profile "${profile[@]}" || lint=1
cp "$RUNNER_TEMP/before-0" "$R/src/aegp/camera.rs"
cp "$RUNNER_TEMP/before-1" "$R/src/aegp/menus.rs"
cp "$RUNNER_TEMP/before-2" crates/bae-aex-host/src/stay.rs
cp "$RUNNER_TEMP/before-3" "$R/src/aegp/profiles.rs"
green filmframe "${filmframe[@]}" || lint=1
green registered "${registered[@]}" || lint=1
green dynamic "${dynamic[@]}" || lint=1
green profile "${profile[@]}" || lint=1

cargo clippy --locked -p bae-aex-runner -p bae-render -p bae-aex-host -p bae-aex --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" || lint=1
python3 .github/touched.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.txt || lint=1
measure_runner profile
git apply -R .github/profile.patch
measure_runner menuupdates
git apply -R .github/menuupdates.patch
measure_runner filmframe
git apply -R .github/filmframe.patch
measure_runner old
exit "$lint"
