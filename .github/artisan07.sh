#!/bin/bash
set -euo pipefail
export XDG_RUNTIME_DIR="$RUNNER_TEMP/desktop"
mkdir -p "$XDG_RUNTIME_DIR" results
chmod 700 "$XDG_RUNTIME_DIR"
export BAE_AEX_RUNNER="$PWD/target/debug/bae-aex-runner" BAE_GPU_BACKEND=vulkan
sudo apt-get update -q
sudo apt-get install -yq libasound2-dev libudev-dev pkg-config libwayland-dev libxkbcommon-dev libfontconfig1-dev libfreetype-dev fonts-liberation mesa-vulkan-drivers
R=crates/bae-aex-runner
packages=(-p bae-aex-runner -p bae-aex-host -p bae-aex -p bae-script -p bae-interop-ae -p bae-motion -p bae-app -p bae-model -p bae-ui-motion)
failed=0
run_check() {
  local name=$1
  shift
  "$@" 2>&1 | tee "results/$name.txt"
}
tests() {
  local name=$1 expected=$2
  shift 2
  if ! run_check "$name" cargo test --locked "$@" --nocapture --test-threads=1 || ! grep -F "test result: ok. $expected passed;" "results/$name.txt"; then
    failed=1
  fi
}
run_check fmt cargo fmt "${packages[@]}" -- --check || failed=1
# The first commit adds just the examiner. Prove the old registration fails.
git restore --source=0b93e7d28ae --worktree -- crates
bash .github/linux.sh
if run_check old-build cargo build --locked -p bae-aex-runner --example artisan --bin bae-aex-runner &&
   ! run_check old-registration cargo test --locked -p bae-aex-runner --test artisan -- --nocapture &&
   grep -F 'renderer descriptions' results/old-registration.txt &&
   grep -F 'test result: FAILED. 0 passed; 1 failed' results/old-registration.txt; then
    echo 'confirmed old registration failure'
else
    failed=1
fi
git restore --worktree -- crates Cargo.toml
bash .github/linux.sh
run_check build cargo build --locked --keep-going "${packages[@]}" || failed=1
if run_check fixtures cargo build --locked --keep-going -p bae-aex-runner --example artisan --example offers_suite --example asks_for_suites --bin bae-aex-runner; then
    tests process 2 -p bae-aex-runner --test artisan --
else
    failed=1
fi
tests runner 8 -p bae-aex-runner --lib -- 'aegp::artisan::' artisan_entries_are_owned_by_the_primary_plugin
tests bridge 3 -p bae-aex --lib -- bins_follow_the_existing_partial_stack pre_artisan_cache_is_probed renderer_lookup_folds_equal_versions
tests motion 2 -p bae-motion --test commands -- renderer_settings_survive renderer_and_private_data
tests records 2 -p bae-interop-ae --test aep_layout -- renderer_records_round_trip_in_both_languages an_uninstalled_renderer_survives
tests script 1 -p bae-script --lib -- registered_renderers_round_trip
if run_check suites cargo test --locked -p bae-aex-runner --lib interface::list -- --ignored --nocapture; then
    python3 "$R/gen/interface.py" "$(find "$HOME/.cargo/registry/src" -type d -name after-effects-sys-0.4.0 -print -quit)" results/suites.txt || failed=1
    python3 "$R/gen/table.py" | tee results/table.txt || failed=1
    cp docs/reference/ae/plugin-interface.tsv results/
    git diff -- docs/reference/ae/plugin-interface.tsv >results/table.diff
else
    failed=1
fi
cargo clippy --locked --keep-going "${packages[@]}" --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" || failed=1
python3 .github/lines.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.txt || failed=1
if test -x target/debug/bae-aex-runner && ! grep -q '^error' results/fixtures.txt; then
    if run_check release cargo build --locked --release -p bae-aex-runner --bin bae-aex-runner; then
        wc -c target/release/bae-aex-runner | tee results/bytes.txt
    else
        failed=1
    fi
fi
exit "$failed"
