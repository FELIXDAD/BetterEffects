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
sudo apt-get install -yq libasound2-dev libudev-dev pkg-config libwayland-dev libxkbcommon-dev libfontconfig1-dev libfreetype-dev mesa-vulkan-drivers 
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
cp crates/bae-ui-motion/src/script_services/frame_jobs.rs "$RUNNER_TEMP/before-0"
sed -i 's/jobs.len() >= 2/jobs.len() >= 3/; s/if wait {/if wait { return Ok(None); } if wait {/' crates/bae-ui-motion/src/script_services/frame_jobs.rs
cp "$R/src/aegp/later.rs" "$RUNNER_TEMP/before-1"
sed -i 's/queue.pending.push_back(request);/drop(request);/' "$R/src/aegp/later.rs"
cp crates/bae-aex-host/src/windows.rs "$RUNNER_TEMP/before-2"
sed -i 's/WORKSPACE.get()?(path, effect, name, toggle)/WORKSPACE.get()?(path, effect + 1, name, toggle)/' crates/bae-aex-host/src/windows.rs
cp "$R/src/aegp/later/draw.rs" "$RUNNER_TEMP/before-3"
sed -i 's/if begin {/if !begin \&\& begin {/' "$R/src/aegp/later/draw.rs"
cp "$R/src/aegp/camera.rs" "$RUNNER_TEMP/before-4"
sed -i 's/frame.slot(layer_id)?.facts.as_ref()?.film/None::<(u8, f64)>/' "$R/src/aegp/camera.rs"
cp "$R/src/aegp/menus.rs" "$RUNNER_TEMP/before-5"
sed -i 's/    !MENU_HOOKS/    MENU_HOOKS/' "$R/src/aegp/menus.rs"
cp crates/bae-aex-host/src/stay.rs "$RUNNER_TEMP/before-6"
sed -i 's/ || self.menu_updates == Some(true)//' crates/bae-aex-host/src/stay.rs
cp "$R/src/aegp/profiles.rs" "$RUNNER_TEMP/before-7"
sed -i 's/filter(|_| !ocio)/filter(|_| true)/' "$R/src/aegp/profiles.rs"
cp "$R/src/aegp/render.rs" "$RUNNER_TEMP/before-8"
sed -i 's/o.time = f.when.time(slot.when.comp_seconds());/o.time = f.when.time(f.when.comp_seconds());/' "$R/src/aegp/render.rs"
cp crates/bae-render/tests/effect_inputs.rs "$RUNNER_TEMP/before-9"
sed -i 's/Some(4) => LayerStage::Nested(Box.*/Some(4) => LayerStage::Rendered,/' crates/bae-render/tests/effect_inputs.rs
jobs=(cargo test --locked -p bae-ui-motion --lib layer_requests_are_bounded_cancellable_and_collected_once)
pickup=(cargo test --locked -p bae-aex-runner --lib resident_checkouts_keep_polling_without_reissuing_a_pending_frame)
panels=(cargo test --locked -p bae-aex-host --lib workspace_routes_have_no_caller_selected_plugin_or_process)
draw=(cargo test --locked -p bae-aex-runner --lib the_first_checkout_starts_one_job_before_the_control_returns)
collect=(cargo test --locked -p bae-ui-motion --lib the_redraw_can_collect_its_pending_picture_without_polling)
filmframe=(cargo test --locked -p bae-aex-runner --lib a_reused_layer_id_reads_the_film_of_this_project_only)
registered=(cargo test --locked -p bae-aex-runner --lib registering_an_update_hook_keeps_the_menu_owner_available)
dynamic=(cargo test --locked -p bae-aex --lib only_a_dynamic_menu_needs_its_owner_before_the_first_command)
profile=(cargo test --locked -p bae-aex-runner --lib ocio_working_profile_takes_precedence_over_the_comp_icc_snapshot)
clock=(cargo test --locked -p bae-aex-runner --lib layer_checkout_defaults_to_the_precomps_own_remapped_time)
nest=(cargo test --locked -p bae-render --features bae-gpu/vulkan --test effect_inputs an_effect_can_read_the_hidden_layer_in_a_nested_comp_at_its_own_time -- --nocapture)
red jobs "${jobs[@]}" || lint=1
red pickup "${pickup[@]}" || lint=1
red panels "${panels[@]}" || lint=1
red draw "${draw[@]}" || lint=1
red collect "${collect[@]}" || lint=1
red filmframe "${filmframe[@]}" || lint=1
red registered "${registered[@]}" || lint=1
red dynamic "${dynamic[@]}" || lint=1
red profile "${profile[@]}" || lint=1
red clock "${clock[@]}" || lint=1
red nest "${nest[@]}" || lint=1
cp "$RUNNER_TEMP/before-0" crates/bae-ui-motion/src/script_services/frame_jobs.rs
cp "$RUNNER_TEMP/before-1" "$R/src/aegp/later.rs"
cp "$RUNNER_TEMP/before-2" crates/bae-aex-host/src/windows.rs
cp "$RUNNER_TEMP/before-3" "$R/src/aegp/later/draw.rs"
cp "$RUNNER_TEMP/before-4" "$R/src/aegp/camera.rs"
cp "$RUNNER_TEMP/before-5" "$R/src/aegp/menus.rs"
cp "$RUNNER_TEMP/before-6" crates/bae-aex-host/src/stay.rs
cp "$RUNNER_TEMP/before-7" "$R/src/aegp/profiles.rs"
cp "$RUNNER_TEMP/before-8" "$R/src/aegp/render.rs"
cp "$RUNNER_TEMP/before-9" crates/bae-render/tests/effect_inputs.rs
green jobs "${jobs[@]}" || lint=1
green pickup "${pickup[@]}" || lint=1
green panels "${panels[@]}" || lint=1
green draw "${draw[@]}" || lint=1
green collect "${collect[@]}" || lint=1
green filmframe "${filmframe[@]}" || lint=1
green registered "${registered[@]}" || lint=1
green dynamic "${dynamic[@]}" || lint=1
green profile "${profile[@]}" || lint=1
green clock "${clock[@]}" || lint=1
green nest "${nest[@]}" || lint=1
green crop cargo test --locked -p bae-aex-runner --lib a_part_of_a_frame_is_cut_out || lint=1
grep -F 'red at both samples inside the hidden precomp' results/nest.txt || lint=1
cargo clippy --locked -p bae-aex-runner -p bae-render -p bae-aex-host -p bae-aex -p bae-script -p bae-ui-motion --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" || lint=1
python3 .github/touched.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.txt || lint=1
measure_runner nested
git apply -R .github/nested.patch
measure_runner profile
git apply -R .github/profile.patch
measure_runner menuupdates
git apply -R .github/menuupdates.patch
measure_runner filmframe
git apply -R .github/filmframe.patch
measure_runner drawjobs
git apply -R .github/drawjobs.patch
measure_runner panevent
git apply -R .github/panevent.patch
measure_runner framepoll
git apply -R .github/framepoll.patch
measure_runner old
exit "$lint"
