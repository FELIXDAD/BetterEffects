#!/usr/bin/env bash
set -eo pipefail
export BAE_HOME="$RUNNER_TEMP/bae-$1" BAE_LANG=en
mkdir -p "$BAE_HOME"
m=crates/bae-ui-motion/src
case "$1" in
  old) git apply tools/ci/review-old.patch ;;
  new) git restore --source=HEAD --worktree -- crates/ ;;
esac
status=0
if [[ $1 == new ]]; then
  cargo fmt -p bae-actions -p bae-ui -p bae-ui-motion -p bae-render -- --check || status=1
  cargo clippy --locked -p bae-actions -p bae-ui -p bae-ui-motion -p bae-render --features bae-gpu/vulkan --all-targets --no-deps -- -D warnings || status=1
  cargo test --locked -p bae-ui --features bae-gpu/vulkan --lib precise_zoom_stops_on_lift_and_keeps_fine_motion || status=1
fi
# Exercise Mac wheel event semantics with egui on Linux, without macOS APIs.
sed -i 's/cfg!(target_os = "macos")/true/g' crates/bae-ui/src/wheel.rs "$m"/{graph,timeline/mod,timeline/wheel}.rs
sed -i '/pub(crate) fn wheel(ui:/,/^}/s/cfg!(target_os = "macos")/true/g' "$m"/viewer/mod.rs
sed -i '/^#\[cfg(target_os = "macos")\]/d' "$m"/{timeline/tests/input,viewer/tests/navigation}.rs
sed -i 's/cfg(all(test, target_os = "macos"))/cfg(test)/g' "$m"/zoom_input.rs
cases=(short_character_panel_keeps_its_offset_while_stepping_fonts duplicate_with_the_timeline_hidden_copies_immediately_and_only_once mac_wheel_ output_to_edits_one_subfolder_without_changing_the_filename)
if [[ $1 == new ]]; then
  cases+=(output_names_expand_in_the_selected_module_and_keep_the_folder_stable)
fi
cargo test --locked -p bae-ui-motion --features bae-gpu/vulkan --lib -- --nocapture --test-threads=1 "${cases[@]}" || status=1
sed -i '/let max = (3\.\.moving\.data\.len())/,/\.unwrap();/ { /\.unwrap();/a\                eprintln!("{} vertices {lo}..{hi} max alpha difference {max}", shape.vertices.len());
}' crates/bae-render/tests/masks.rs
cargo test --locked -p bae-render --features bae-gpu/vulkan --test masks expansion_at_corners_and_across_zero_or_a_disappearing_edge -- --nocapture || status=1
cargo test --locked -p bae-render --features bae-gpu/vulkan --lib animated_expansion_shutter_cost -- --ignored --nocapture || status=1
exit "$status"
