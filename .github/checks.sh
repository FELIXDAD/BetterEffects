#!/bin/bash
set -euo pipefail
R=crates/bae-aex-runner
S=crates/bae-ui-motion
mkdir -p results
run() {
  local name=$1
  shift
  "$@" 2>&1 | tee "results/$name.txt"
}
red() {
  local name=$1
  shift
  if run "old-$name" "$@"; then echo "$name should fail before the change"; exit 1; fi
  grep -F 'test result: FAILED' "results/old-$name.txt"
}
build() {
  run "build-$1" cargo build --locked -p bae-aex-runner --bin bae-aex-runner --example monitor_answers --example field_answers
}
edit() {
  local f=$1
  shift
  git apply --whitespace=nowarn "$@" ".github/$f.patch"
}
before() {
  edit keys -R
  edit settings -R
  edit notify -R
}
bytes() {
  mkdir -p "measured/$1"
  run "release-$1" cargo build --locked --release -p bae -p bae-aex-runner --bin bae --bin bae-aex-runner
  cp target/release/{bae,bae-aex-runner}.exe "measured/$1/"
  wc -c "measured/$1"/*.exe | tee -a results/bytes.txt
}
crate_args=(-p bae-aex-host -p bae-aex-runner -p bae-aex -p bae-ui-motion)
cargo fmt --check "${crate_args[@]}"
if [[ "$RUNNER_OS" == Linux ]]; then
  sudo apt-get update -q
  sudo apt-get install -yq libasound2-dev libudev-dev pkg-config libwayland-dev libxkbcommon-dev libfontconfig1-dev libfreetype-dev fonts-liberation mesa-vulkan-drivers
  export XDG_RUNTIME_DIR="$RUNNER_TEMP/desktop"
  mkdir -p "$XDG_RUNTIME_DIR"; chmod 700 "$XDG_RUNTIME_DIR"
  before
  bash .github/linux.sh
  build register
  red register cargo test --locked -p bae-aex-runner --test stays a_queue_listener_stays_without_an_idle_hook -- --nocapture
  red control cargo test --locked -p bae-ui-motion --lib idle_time_ends_and_keys_wait_their_turn -- --nocapture
  edit notify
  build settings
  red settings cargo test --locked -p bae-aex-runner --test stays a_queue_listener_stays_without_an_idle_hook -- --nocapture
  grep -F 'AEGP_GetNumJobItemRenderSettings' results/old-settings.txt
  edit settings
  edit keys
else
  sed -i '/^\[profile.dev.package."\*"\]/{n;s/opt-level = 2/opt-level = 0/;}' Cargo.toml
fi
build new
ok=0
run monitor cargo test --locked -p bae-aex-runner --test stays a_queue_listener_stays_without_an_idle_hook -- --nocapture || ok=1
run events cargo test --locked -p bae-aex-runner --lib -- only_consecutive_updates_of_the_same_job_are_coalesced a_handle_is_where_the_layer_is_seen a_plugin_draws_its_control_and_follows_the_pointer changing_slider_values_preserves_the_registered_fields interface::what_was_compared_is_there --test-threads=1 --nocapture || ok=1
run cache cargo test --locked -p bae-aex --lib those_that_ask_for_idle_time_are_started -- --nocapture || ok=1
run queue cargo test --locked -p bae-ui-motion --lib -- idle_time_ends_and_keys_wait_their_turn a_slow_draw_keeps_one_press_and_its_release queue_bookkeeping duplicate_and_add_output_keep_module_settings_and_allocate_independent_paths --test-threads=1 --nocapture || ok=1
run suites cargo test --locked -p bae-aex-runner --lib interface::list -- --ignored --nocapture || ok=1
if [[ "$RUNNER_OS" == Linux ]]; then
  python3 "$R/gen/interface.py" ~/.cargo/registry/src/*/after-effects-sys-0.4.0 results/suites.txt
  python3 "$R/gen/table.py" | tee results/table.txt
  cp docs/reference/ae/plugin-interface.tsv results/
  python3 .github/compare.py || ok=1
else
  run clippy cargo clippy --locked "${crate_args[@]}" --all-targets --no-deps -- -D warnings || ok=1
  cargo build --locked -p bae-aex-runner --example window_answers
  python -m pip install -q pillow comtypes psutil
  before
  bytes before
  for patch in notify settings keys; do
    edit "$patch"
    if [[ "$patch" == keys ]]; then bytes after; else bytes "$patch"; fi
  done
  run playback python -u .github/playback.py || ok=1
fi
exit "$ok"
