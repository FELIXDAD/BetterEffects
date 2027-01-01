set -euo pipefail
function run_tests() {
  cargo --config 'profile.dev.package."*".opt-level=0' --config 'profile.dev.package.bae-track.opt-level=0' \
    test --locked --lib "$@"
}
dir=crates/bae-ui-motion/src/timeline
shell=apps/bae/src/shell/floating.rs
cat tools/ci/bench.rs >> "$dir/tests/layer_bars.rs"
function run_bench() {
  run_tests -p bae-ui-motion measure_timeline_steady_frames -- --ignored --nocapture --test-threads=1
}
function restore_new() {
  git restore --source HEAD --worktree -- "$dir/layer_bar.rs" "$dir/markers.rs" "$dir/tests/markers.rs" "$shell"
}
trap restore_new EXIT
if [[ "$GITHUB_REF_NAME" == *linux2 ]]; then
  base=$(git rev-parse HEAD~4)
  git restore --source "$base" --worktree -- "$dir/layer_bar.rs" "$dir/markers.rs" "$dir/tests/markers.rs" "$shell"
  echo >> "$shell"
  git show HEAD:"$shell" | sed -n '/^fn first_floating_pass_keeps_the_shared_font_atlas/,/^}/p' | sed '1i#[test]' >> "$shell"
  run_bench
  set +e
  run_tests -p bae-shell -- --test-threads=1 first_floating_pass_keeps > reports/old.log 2>&1
  old=$?
  set -e
  tail -50 reports/old.log
  [[ "$old" == 101 ]]
  grep -q 'the nested pass replaced' reports/old.log
  restore_new
fi
run_tests -p bae-shell -p bae-ui-motion --no-fail-fast -- --test-threads=1 first_floating_pass_keeps layer_marker_text_clears_the_duration_band
run_bench
