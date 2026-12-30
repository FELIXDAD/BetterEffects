#!/bin/bash
# Check each draft by itself. Only the effect-menu path builds on startup.
set -euo pipefail
out=results
run() {
  local name=$1
  shift
  "$@" 2>&1 | tee "$out/$name.txt"
}
change() {
  git apply ".github/focus-$1.patch"
}
restore() {
  git apply -R ".github/focus-$1.patch"
}
build() {
  run "build-$1" cargo build --locked -p bae-aex-runner --bin bae-aex-runner --example "$2"
}
test_case() {
  local label=$1 package=$2 kind=$3 name=$4 status=0
  local flags=(--lib)
  if [[ "$kind" != lib ]]; then flags=(--test "$kind"); fi
  run "$label" cargo test --locked -p "$package" "${flags[@]}" "$name" -- --test-threads=1 --nocapture || status=$?
  if [[ "$label" == old-* ]]; then
    [[ "$status" != 0 ]] && grep -F 'test result: FAILED' "$out/$label.txt" && grep -F "$name" "$out/$label.txt"
  else
    [[ "$status" == 0 ]] && grep -F '1 passed' "$out/$label.txt"
  fi
}
cases() {
  local k=$1 prefix=$2
  case "$k" in
    js)
      test_case "${prefix}exception" bae-aex-runner lib a_plugin_gets_the_exception_in_the_error_handle
      test_case "${prefix}script" bae-script lib plugin_scripts_distinguish_null_and_exceptions_in_a_shared_session
      ;;
    group)
      test_case "${prefix}group" bae-aex-runner lib a_group_can_request_its_drawing_area_during_the_first_update
      ;;
    menus)
      build "${prefix}menu" stays
      test_case "${prefix}localmenu" bae-aex-runner lib commands_are_shown_and_run
      test_case "${prefix}menu" bae-aex-runner stays an_effect_registers_its_own_window_command
      if [[ -z "$prefix" ]]; then
        test_case menu-state bae-aex lib menus_in_one_file_have_independent_states
      fi
      ;;
    handled)
      test_case "${prefix}handled" bae-ui-motion lib only_a_declined_handle_press_goes_back_to_selection
      ;;
    keys)
      test_case "${prefix}keys" bae-ui lib a_selected_effect_leaves_shortcuts_alone_until_clicked
      ;;
    idle|cancel)
      # Earlier red/green comparisons used the same tests. Check each extracted draft's targets here.
      run "isolated-$k" cargo check --locked -p bae-aex-runner -p bae-aex-host -p bae-aex --all-targets
      ;;
  esac
}
mkdir -p results measured
if [[ "$RUNNER_OS" == Linux ]]; then
  sudo apt-get update -q
  sudo apt-get install -yq libasound2-dev libudev-dev pkg-config libwayland-dev libxkbcommon-dev libfontconfig1-dev libfreetype-dev fonts-liberation mesa-vulkan-drivers
  bash .github/ci-linux.sh
  export XDG_RUNTIME_DIR="$RUNNER_TEMP/desktop"
  mkdir -p "$XDG_RUNTIME_DIR"
  chmod 700 "$XDG_RUNTIME_DIR"
else
  sed -i '/^\[profile.dev.package."\*"\]/{n;s/opt-level = 2/opt-level = 0/;}' Cargo.toml
fi
for k in $DRAFTS; do
  if [[ "$k" == menus ]]; then change startup; fi
  source_patch="$k"
  if [[ "$k" == group || "$k" == idle ]]; then
    change js
    source_patch="$k-on-js"
  fi
  if [[ "$RUNNER_OS" == Linux && -f ".github/focus-old-$k.patch" ]]; then
    change "old-$k"
    cases "$k" old-
    restore "old-$k"
  fi
  change "$source_patch"
  cases "$k" ""
  crates=()
  case "$k" in
    js) crates=(-p bae-shell -p bae-aex-runner -p bae-script);;
    idle) crates=(-p bae-aex-runner);;
    menus|group) crates=(-p bae-aex-runner -p bae-aex-host -p bae-aex -p bae-ui-motion);;
    keys) crates=(-p bae-ui -p bae-ui-motion);;
    handled) crates=(-p bae-aex -p bae-aex-host -p bae-ui-motion);;
    cancel) crates=(-p bae-aex -p bae-aex-runner -p bae-aex-host -p bae-ipc);;
  esac
  if [[ "$RUNNER_OS" == Linux ]]; then
    run "check-$k" cargo check --locked "${crates[@]}" --all-targets
  else
    # Each changed Rust file was checked as LF when assembling its patch.
    if [[ "$k" == js || "$k" == group ]]; then
      build "$k" asks_first
      cp target/debug/examples/asks_first.dll "measured/$k.dll"
    fi
    run "clippy-$k" cargo clippy --locked "${crates[@]}" --all-targets --no-deps -- -D warnings
  fi
  restore "$source_patch"
  if [[ "$k" == group || "$k" == idle ]]; then restore js; fi
  if [[ "$k" == menus ]]; then restore startup; fi
done
