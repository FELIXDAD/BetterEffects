#!/bin/bash
set -euo pipefail
export XDG_RUNTIME_DIR="$RUNNER_TEMP/desktop"
mkdir -p "$XDG_RUNTIME_DIR" results
chmod 700 "$XDG_RUNTIME_DIR"
export BAE_AEX_RUNNER="$PWD/target/debug/bae-aex-runner" BAE_GPU_BACKEND=vulkan
sudo apt-get update -q
sudo apt-get install -yq libasound2-dev libudev-dev pkg-config libwayland-dev libxkbcommon-dev libfontconfig1-dev libfreetype-dev fonts-liberation mesa-vulkan-drivers
export LC_ALL=C
failed=0
measure() {
    local tag=$1 bin=$2 path=target/release/$2 prefix=results/$1-$2
    if ! cargo rustc --release --locked -p "$bin" --bin "$bin" -- -C strip=none 2>&1 |tee "$prefix.build"; then
        failed=1
        return
    fi
    nm --defined-only -S --size-sort --radix=d "$path" |c++filt -s rust |gzip -1 > "$prefix.nm.gz"
    size -A -d "$path" > "$prefix.sections"
    strip -s -o "$RUNNER_TEMP/stripped" "$path"
    wc -c <"$RUNNER_TEMP/stripped" |tee "$prefix.bytes"
    readelf -SW "$RUNNER_TEMP/stripped" > "$prefix.elf"
}
R=crates/bae-aex-runner
packages=(-p bae-aex-runner -p bae-aex-host -p bae-aex -p bae-script -p bae-interop-ae -p bae-motion -p bae-app -p bae-model -p bae-ui-motion -p bae-render -p bae-anim)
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
packages=(-p bae-aex-runner -p bae-aex-host -p bae-aex -p bae-ui-motion -p bae-render)
run_check fmt cargo fmt "${packages[@]}" -- --check || failed=1
bash .github/linux.sh
if run_check fixtures cargo build --locked --keep-going -p bae-aex-runner --example artisan --bin bae-aex-runner; then
    tests process 2 -p bae-aex-runner --test artisan -- interactive_draws_controls_between_prepare_and_swap isolated_artisan_stops_on_lost_or_wedged_draw_and_reopens_cleanly
else failed=1; fi
tests restart 2 -p bae-aex --lib -- renderer_restart_is_limited_to_one_wanted_preview viewer_context_is_nested_and_retired_before_export
tests nested 1 -p bae-ui-motion --lib -- nested_artisan_selection_changes_the_preview_wait_decision
tests runner 2 -p bae-aex-runner --lib -- viewport_pairs_are_local_to_the_active_view window_query_data_stays_with_one_instance_and_context
cargo clippy --locked --keep-going "${packages[@]}" --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" || failed=1
python3 .github/lines.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.txt || failed=1
if run_check suites cargo test --locked -p bae-aex-runner --lib interface::list -- --ignored --nocapture; then
    python3 "$R/gen/interface.py" "$(find "$HOME/.cargo/registry/src" -type d -name after-effects-sys-0.4.0 -print -quit)" results/suites.txt || failed=1
    python3 "$R/gen/table.py" | tee results/table.txt || failed=1
    cp docs/reference/ae/plugin-interface.tsv results/
    git diff -- docs/reference/ae/plugin-interface.tsv >results/table.diff
else
    failed=1
fi
measure final bae-aex-runner
measure final bae
exit "$failed"
