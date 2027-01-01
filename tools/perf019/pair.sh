#!/usr/bin/env bash
set -euo pipefail
export BAE_REQUIRE_GPU=1 BAE_GPU_VALIDATION=0
export CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 CARGO_PROFILE_RELEASE_DEBUG=0
export CARGO_PROFILE_RELEASE_STRIP=none
export BAE_SEQUENCE_FPS=30 BAE_SEQUENCE_HZ=60 BAE_SEQUENCE_MODE=play
kit="$RUNNER_TEMP/perf019"
out="$RUNNER_TEMP/results"
mkdir -p "$out"
if [[ $RUNNER_OS = Windows ]]; then
  export WGPU_BACKEND=dx12 WGPU_DX12_COMPILER=fxc BAE_GPU_BACKEND=dx12
  export BAE_SEQUENCE="$(cygpath -am "$PWD/h264-2160.mp4")"
  py=python
else
  export BAE_SEQUENCE="$PWD/h264-2160.mp4"
  py=python3
fi
"$py" "$kit/generate.py" generate
status=0
run() {
  local name=$1
  shift
  echo "## $name $LABEL"
  "$@" 2>&1 | tee "$out/$LABEL-$name.txt" || status=1
}
for LABEL in base after; do
  export LABEL BAE_CHECK_BUILD="$LABEL" BAE_HOME="$RUNNER_TEMP/home-$LABEL"
  rev=$(awk -v k=$LABEL '$1==k{print $2}' "$kit/pair.tsv")
  git switch --quiet --detach "$rev"
  if [[ $LABEL = after ]]; then
    run runner-clippy cargo clippy --locked --release -p bae-aex-runner --bin bae-aex-runner --no-deps -- -D warnings
  fi
  "$py" "$kit/fixtures.py"
  cargo build --locked --release -p bae-aex-runner --example takes_memory 2>&1 | tee "$out/$LABEL-example.log"
  args=(cargo test --locked --release)
  opts=(--test-threads=1 --nocapture)
  run fx "${args[@]}" -p bae-effects --test perf019 -- "${opts[@]}"
  run memory "${args[@]}" -p bae-media --lib -- perf019_cycles simultaneous_movie_positions one_texture_slot "${opts[@]}"
  run ruler "${args[@]}" -p bae-ui-motion --lib -- feedback_ruler_timing the_ruler_uses "${opts[@]}"
  export COMPS=300
  run panel "${args[@]}" -p bae-ui-motion --lib -- panel_switch_3653 "${opts[@]}"
  for PAIR in offset one; do
    export PAIR
    run "sequence-$PAIR" "${args[@]}" -p bae-ui-motion --lib -- tests::playback_sequence::playback_sequence --exact --ignored "${opts[@]}"
  done
  export PROFILE_3207=normal
  run stack "${args[@]}" -p bae-aex-runner --test stack_perf -- "${opts[@]}"
  export WIDTH=1920
  for MODE in read24 write24; do
    export MODE
    run "slot-$MODE" "${args[@]}" -p bae-aex-runner --test slot_perf -- "${opts[@]}"
  done
  unset MODE
  if [[ $LABEL = after ]]; then
    run anim "${args[@]}" -p bae-anim --lib -- sharing:: shared_eval "${opts[@]}"
    run aex "${args[@]}" -p bae-aex --lib -- input_reuse:: "${opts[@]}"
    run effects "${args[@]}" -p bae-effects --test generate --test immersive --test keying_matte -- vegas_ vr_blur_ vr_glow_ blur_and_glow guided_matte "${opts[@]}"
    run looks "${args[@]}" -p bae-render --test effect_inputs -- the_first_effect_in_a_stack "${opts[@]}"
  fi
  git restore -- crates
  rm -f crates/bae-effects/tests/perf019.rs crates/bae-aex-runner/tests/{slot,stack}_perf.rs crates/bae-ui-motion/src/tests/panel3653.rs
  df -h .
done
exit "$status"
