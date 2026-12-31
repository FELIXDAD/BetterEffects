set -euo pipefail
export BAE_GPU_BACKEND=vulkan BAE_REQUIRE_GPU=1 XDG_RUNTIME_DIR="$RUNNER_TEMP"
export FIXTURE="$RUNNER_TEMP/test.bae" RUNNER3653="$PWD/target/release/bae-aex-runner" RUST_BACKTRACE=1
{ uname -a; nproc; free -m; cat /sys/fs/cgroup/memory.max || true; } | tee results/machine.txt
for mode in before after;do
  git restore -- apps crates
  if [[ $mode == before ]];then git apply checks/before.patch -R;fi
  python3 checks/linux.py;python3 checks/patch.py
  cargo build --release --locked -p bae -p bae-gpu --features bae-gpu/vulkan --bin bae > results/build-$mode.txt 2>&1 || { tail -75 results/build-$mode.txt; exit 1; }
  CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 cargo build --release --locked -p bae-aex-runner --bin bae-aex-runner --example takes_memory > results/runner-$mode.txt 2>&1 || { tail -50 results/runner-$mode.txt; exit 1; }
  stat --format='%n %s' target/release/{bae,bae-aex-runner} |tee results/size-$mode.txt
  for CASE in generate stopped live;do
    if [[ $mode == after && $CASE == generate ]];then continue;fi
    export CASE BAE_HOME="$RUNNER_TEMP/home-$mode-$CASE" BAE_TAKES_MEMORY_LOG="$RUNNER_TEMP/$mode-$CASE.log"
    mkdir -p "$BAE_HOME";touch "$BAE_TAKES_MEMORY_LOG"
    timeout 480 /usr/bin/time -v target/release/bae 2>&1 |tee "results/$mode-$CASE.txt"
    sort "$BAE_TAKES_MEMORY_LOG" |uniq -c |tee "results/pids-$mode-$CASE.txt"
  done
  df -h .
done
python3 checks/verify.py |tee results/check.txt
