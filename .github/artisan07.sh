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
measure shared bae-aex-runner
measure shared bae
if run_check fixtures cargo build --locked -p bae-aex-runner --example artisan --example talks --bin bae-aex-runner; then
  tests listipc 1 -p bae-aex-runner --test suites -- layers_told_once_are_the_ones_told_whole
  sed -e 's/renderer_writes_the_shared_destination_in_each_depth/interactive_renderer_before_canvas_bridge/' -e 's/!r.interactive/r.interactive/' -e 's/\[\&one\[\.\.\], \&zero, \&one, \&zero\]/[\&one[..], \&zero, \&zero, \&one]/' "$R"/tests/artisan.rs > "$R"/tests/view_red.rs
  if run_check red cargo test --locked -p bae-aex-runner --test view_red -- interactive_renderer_before_canvas_bridge --nocapture || ! grep -F 'renderer draw failed' results/red.txt; then failed=1; fi
  rm "$R"/tests/view_red.rs
else
  failed=1
fi
tests layers 2 -p bae-aex-host --lib -- list_identity_skips_stream_payload a_list_has_the_number_of_what_is_in_it
tests entries 3 -p bae-aex --lib -- renderer_lookup_folds_equal_versions a_long_edit_is_not_idle_time editor_bytes_survive_undo_redo_and_reopening
tests access 2 -p bae-aex-runner --lib -- query_validates_spaces_handles_times_and_matrix_lifetime selection_is_scoped_and_invalid_indices_leave_it_unchanged
cargo clippy --locked --keep-going "${packages[@]}" --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" || failed=1
python3 .github/lines.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.txt || failed=1
exit "$failed"
