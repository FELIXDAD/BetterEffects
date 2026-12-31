#!/bin/bash
set -euo pipefail
export PYTHONUTF8=1
R=crates/bae-aex-runner
run() {
  local name=$1
  shift
  "$@" 2>&1 | tee "results/$name.txt"
}
build() {
  run "build-$1" cargo build --locked -p bae-aex-runner --bin bae-aex-runner --example examiner --example window_answers
}
bytes() {
  run "release-$1" cargo build --locked --release -p bae -p bae-aex-runner --bin bae --bin bae-aex-runner
  echo "$1" >> results/bytes.txt
  wc -c target/release/{bae,bae-aex-runner}.exe | tee -a results/bytes.txt
}
if [[ "$RUNNER_OS" == Linux ]]; then
  sudo apt-get update -q
  sudo apt-get install -yq libasound2-dev libudev-dev pkg-config libwayland-dev libxkbcommon-dev libfontconfig1-dev libfreetype-dev fonts-liberation
  bash .github/linux.sh
  git apply --whitespace=nowarn -R .github/new.patch
  build red
  if run old-options cargo test --locked -p bae-aex-runner --lib -- requested_item_switches_reach_the_draw disabled_effect_answers_only_for_its_live_context --nocapture; then exit 1;fi
  grep -a 'requested_item_switches_reach_the_draw .*FAILED' results/old-options.txt
  grep -a 'disabled_effect_answers_only_for_its_live_context .*FAILED' results/old-options.txt
  if run old-focus cargo test --locked -p bae-aex-runner --test suites optional_windows_keep_working_without_a_desktop_host -- --nocapture; then exit 1;fi
  grep -a 'optional_windows_keep_working_without_a_desktop_host .*FAILED' results/old-focus.txt
  git apply --whitespace=nowarn .github/new.patch
else
  sed -i '/^\[profile.dev.package."\*"\]/{n;s/opt-level = 2/opt-level = 0/;}' Cargo.toml
fi
build new
ok=0
run options cargo test --locked -p bae-aex-runner --lib -- requested_item_switches_reach_the_draw disabled_effect_answers_only_for_its_live_context foreground_returns_only_to_the_saved_window --nocapture || ok=1
run focus cargo test --locked -p bae-aex-runner --test suites optional_windows_keep_working_without_a_desktop_host -- --nocapture || ok=1
run watchdog cargo test --locked -p bae-aex-host --lib -- a_frame_nobody_wants_is_given_up_after_the_first_seconds a_slow_frame_is_not_cut_short --nocapture || ok=1
run switches cargo test --locked -p bae-render --test layer_quality the_export_settings_for_the_layers_switches -- --nocapture || ok=1
if [[ "$RUNNER_OS" == Windows ]]; then
run examiner cargo test --locked -p bae-aex-runner --test suites -- examiner_ --nocapture || ok=1
run media cargo test --locked -p bae-media --test images exr_image_is_the_root_rgba_like_ae -- --nocapture || ok=1
run sequence cargo test --locked -p bae-aex --lib effect::channels:: -- --nocapture || ok=1
fi
run interface cargo test --locked -p bae-aex-runner --lib -- interface::what_was_compared_is_there --nocapture || ok=1
run suites cargo test --locked -p bae-aex-runner --lib interface::list -- --ignored --nocapture || ok=1
if [[ "$RUNNER_OS" == Linux ]]; then
  run clippy cargo clippy --locked -p bae-aex-host -p bae-aex-runner -p bae-aex -p bae-media -p bae-render -p bae-ipc --all-targets --no-deps || ok=1
else
  run clippy cargo clippy --locked -p bae-aex-host -p bae-aex-runner -p bae-aex -p bae-media -p bae-render -p bae-ipc -p bae-script -p bae-ui-motion --all-targets --no-deps -- -D warnings || ok=1
fi
if [[ "$RUNNER_OS" == Windows ]]; then
  git apply --whitespace=nowarn -R .github/all.patch
  cp .github/red.rs "$R/tests/suites.rs"
  bytes before
  cargo build --locked --release -p bae-aex-runner --example examiner
  python .github/bench.py before
  run ordinary-before cargo test --release --locked -p bae-aex-runner --test suites ordinary_layers_cost -- --nocapture
  git restore "$R/tests/suites.rs"
  git apply --whitespace=nowarn .github/channels.patch
  bytes channels
  git apply --whitespace=nowarn .github/mix.patch
  bytes sound
  git apply --whitespace=nowarn .github/last.patch
  bytes all
  run size cargo xtask size --no-build --no-breakdown || ok=1
  python .github/bench.py after
  run ordinary-after cargo test --release --locked -p bae-aex-runner --test suites ordinary_layers_cost -- --nocapture
  run exr cargo test --release --locked -p bae-aex --lib still_plane_cost -- --nocapture
  export BAE_SOUND="$(cygpath -aw bench.wav)"
  run sound cargo test --release --locked -p bae-render --lib comp_sound_cost -- --ignored --nocapture
fi
exit "$ok"
