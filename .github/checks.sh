#!/bin/bash
set -euo pipefail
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
green() {
  local name=$1 count=$2
  shift 2
  run_check "new-$name" cargo test --locked "$@" || return 1
  grep -F "$count passed; 0 failed;" "results/new-$name.log"
}
sed -i '/^\[profile.dev.package."\*"\]/{n;s/opt-level = 2/opt-level = 0/;}' Cargo.toml
  failed=0
  green save 1 -p bae-shell "${gpu[@]}" --lib idle_effect_save_waits_for_disk_and_leaves_an_existing_save_alone -- --test-threads=1 || failed=1
  cargo clippy --locked --keep-going --no-deps --all-targets -p bae-shell "${gpu[@]}" --message-format=json > "$RUNNER_TEMP/lints.jsonl" 2>results/clippy-build.log || failed=1
  python .github/touched.py "$RUNNER_TEMP/lints.jsonl" >results/clippy.txt || failed=1
  tail -12 results/clippy.txt
  exit "$failed"
