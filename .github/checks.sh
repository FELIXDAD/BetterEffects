#!/bin/bash
set -euo pipefail
export LC_ALL=C
mkdir -p results
failed=0
pkgs=(-p bae-aex-runner -p bae-aex-host -p bae-aex -p bae-render -p bae-ui-motion)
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
lights=still_lights_state_intervals
phase=an_effect_is_told_the_shutter_of_a_blurred_layer
texture=an_editor_can_hold_the_input_and_a_selected_texture_at_the_same_time
drag=a_camera_drag_reaches_effect_layer_queries_before_release
red runner bae-aex-runner "$lights" "$phase" "$texture"
red viewer bae-ui-motion "$drag"
git restore --source="$after" --worktree --pathspec-from-file=results/changed.txt
git diff --exit-code "$after" -- $(cat results/changed.txt)
green runner bae-aex-runner "$lights" "$phase" "$texture" still_lights_unknown_or_moving_inputs_keep_the_interval its_own_layer_can_be_another_picture_than_its_input a_new_effect_gets_the_dialog_it_asks_for a_plugin_answers_a_changed_parameter dialog_owns_menu_text_and_restores_ui_flags
green viewer bae-ui-motion "$drag" camera_tools_move_the_default_camera_or_the_camera_layer the_default_camera_is_turned_in_the_project
green effect bae-aex still_lights_only_the_owning_layer_can_confirm_the_state cached_layer_slots_follow_the_binding_and_keep_the_plugin_index a_blurred_layers_plug_in_is_told_the_shutter editor_bytes_survive_undo_redo_and_reopening other_layer_and_other_parameters_survive_dialog_and_undo same_parameter_warns_and_undo_restores_the_concurrent_value
green render bae-render still_lights_checks_the_layer_through_its_parents
if [[ $RUNNER_OS == Linux ]]; then
    cargo clippy --locked --keep-going "${pkgs[@]}" --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" 2>results/clippy-build.log || failed=1
    python3 .github/lines.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.log || failed=1
else
    run clippy cargo clippy --locked --keep-going "${pkgs[@]}" --all-targets -- -D warnings || failed=1
fi
if [[ $RUNNER_OS == Windows ]]; then source .github/probes.sh; fi
exit "$failed"
