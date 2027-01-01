#!/bin/bash
set -euo pipefail
export LC_ALL=C
mkdir -p results
failed=0
pkgs=(-p bae-aex-runner)
case "$RUNNER_OS" in
    Linux)
        export XDG_RUNTIME_DIR="$RUNNER_TEMP/desktop"
        mkdir -p "$XDG_RUNTIME_DIR"
        chmod 700 "$XDG_RUNTIME_DIR"
        sudo apt-get update -q > results/system.log
        sudo apt-get install -yq libasound2-dev libudev-dev pkg-config libwayland-dev libxkbcommon-dev libfontconfig1-dev libfreetype-dev fonts-liberation mesa-vulkan-drivers >> results/system.log
        export BAE_GPU_BACKEND=vulkan
        ;;
esac
run() {
    local log=results/$1.log
    shift
    if "$@" > "$log" 2>&1; then tail -5 "$log"; else tail -40 "$log"; return 1; fi
}
red() {
    local name=$1 pkg=$2 t log=results/red-$1.log
    shift 2
    if run "red-$name" cargo test --locked -p "$pkg" --lib -- "$@" --test-threads=1; then
        echo "Unexpected pass: $name"
        failed=1
    fi
    for t in "$@"; do
        if ! grep -F "::$t ... FAILED" "$log" || ! grep -E "::$t'.*panicked at" "$log"; then
            echo "Missing failing assertion: $t"
            failed=1
        fi
    done
    grep -F "test result: FAILED. 0 passed; $# failed;" "$log" || failed=1
}
green() {
    local name=$1 pkg=$2 log=results/green-$1.log
    shift 2
    local target=(--lib)
    if [[ $pkg == bae-render ]]; then target=(--test effect_inputs); fi
    run "green-$name" cargo test --locked -p "$pkg" "${target[@]}" -- "$@" --test-threads=1 || failed=1
    for t in "$@"; do grep -E "( |::)$t \.\.\. ok" "$log" || failed=1; done
}
test "$(git rev-parse HEAD^)" = "$(tr -d "\r\n" < .github/green)"
before=$(tr -d "\r\n" < .github/red)
after=$(tr -d "\r\n" < .github/green)
git diff --name-only "$before" "$after" > results/changed.txt
cat .github/{base,red,green} > results/versions.txt
git diff -U0 "$(tr -d "\r\n" < .github/base)" "$after" > .github/edits.txt
run fmt cargo fmt "${pkgs[@]}" -- --check || failed=1
git restore --source="$before" --worktree --pathspec-from-file=results/changed.txt
if [[ $RUNNER_OS == Linux ]]; then bash .github/linux.sh; fi
tests=(
  a_layer_tree_is_walked_and_a_missing_one_asked_for
  frame_layers_answer_from_what_bae_sent
  pre_render_receives_complete_callback_tables
  foreign_slots_must_not_return_text_or_low_addresses_as_data
)
extras=(
  host_handles_ignore_a_second_disposal
  callback_addresses_are_the_tables_functions
  all_host_tables_have_extension_slots
  layer_streams_read_what_bae_sent
  layers_have_the_streams_of_ae
  masks_and_outlines
  a_mask_of_shapes_is_told_where_it_is_in_the_layer
)
if [[ $RUNNER_OS == Windows ]]; then
    tests+=(host_rejects_bad_data_in_a_readable_foreign_slot)
    extras+=(host_locks_a_readable_plugin_pointer_without_owning_it host_rejects_an_unreadable_handle)
fi
red runner bae-aex-runner "${tests[@]}"
git restore --source="$after" --worktree --pathspec-from-file=results/changed.txt
git diff --exit-code "$after" -- $(cat results/changed.txt)
green runner bae-aex-runner "${tests[@]}" "${extras[@]}"
if [[ $RUNNER_OS == Linux ]]; then
    cargo clippy --locked --keep-going "${pkgs[@]}" --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" 2>results/clippy-build.log || failed=1
    python3 .github/lines.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.log || failed=1
else
    run clippy cargo clippy --locked --keep-going "${pkgs[@]}" --all-targets -- -D warnings || failed=1
fi
exit "$failed"
