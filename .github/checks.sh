#!/bin/bash
set -euo pipefail
source .github/refs.sh
mkdir -p results "$RUNNER_TEMP/sdk018"
export BAE_HOME="$RUNNER_TEMP/sdk018"
R=crates/bae-aex-runner
ext=.exe
gpu=()
if [[ $RUNNER_OS == Linux ]]; then
  ext=
  gpu=(--features bae-gpu/vulkan)
  export XDG_RUNTIME_DIR="$RUNNER_TEMP/desktop"
  mkdir -p "$XDG_RUNTIME_DIR"
  chmod 700 "$XDG_RUNTIME_DIR"
  export BAE_GPU_BACKEND=vulkan
else
  export BAE_GPU_BACKEND=dx12
fi
export BAE_GPU_ADAPTER=software BAE_GPU_VALIDATION=0
run_check() {
  local name=$1
  shift
  echo "== $name =="
  "$@" > "results/$name.log" 2>&1 || { tail -32 "results/$name.log"; return 1; }
  tail -4 "results/$name.log"
}
source_at() {
  # Only files in an ephemeral CI checkout are changed. Both builds use the same tools.
  git restore --source="$1" --worktree -- crates apps tools docs Cargo.toml Cargo.lock
  if [[ $1 == "$base" ]]; then
    git diff --name-only --diff-filter=A -z "$base" "$batch" -- crates | while IFS= read -r -d '' p; do test ! -f "$p"; done
  fi
  if [[ $RUNNER_OS == Linux ]]; then
    bash .github/linux.sh
  else
    sed -i '/^\[profile.dev.package."\*"\]/{n;s/opt-level = 2/opt-level = 0/;}' Cargo.toml
  fi
}
green() {
  local name=$1 count=$2
  shift 2
  run_check "new-$name" cargo test --locked "$@" || return 1
  grep -F "$count passed; 0 failed;" "results/new-$name.log"
}
case "$1" in
tests)
  failed=0
  source_at "$batch"
  git apply .github/linux-cep-test.patch
  green save 2 -p bae-shell "${gpu[@]}" --lib idle_effect_save_ -- --test-threads=1 || failed=1
  cargo clippy --locked --keep-going --no-deps --all-targets -p bae-shell "${gpu[@]}" --message-format=json > "$RUNNER_TEMP/lints.jsonl" 2>results/clippy-build.log || failed=1
  python .github/touched.py "$RUNNER_TEMP/lints.jsonl" >results/clippy.txt || failed=1
  tail -12 results/clippy.txt
  exit "$failed"
  ;;
tools)
  git restore --source="$tools" --worktree -- crates apps tools docs Cargo.toml Cargo.lock
  bash .github/linux-tools.sh
  green toolbar 2 -p bae-ui-motion --lib -- --test-threads=1 registered_tool_ids_round_trip_through_the_toolbar none_and_camera_survive_another_event_until_a_user_selection
  cargo clippy --locked --keep-going --no-deps --all-targets -p bae-aex-runner -p bae-ui-motion --message-format=json > "$RUNNER_TEMP/tool-lints.jsonl" 2>results/tool-clippy-build.log
  python .github/touched.py "$RUNNER_TEMP/tool-lints.jsonl" .github/tools.delta | tee results/clippy-tools.txt
  ;;
esac
