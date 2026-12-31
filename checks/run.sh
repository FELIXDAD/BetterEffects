set -euo pipefail
export BAE_GPU_BACKEND=vulkan BAE_REQUIRE_GPU=1 XDG_RUNTIME_DIR="$RUNNER_TEMP"
export FIXTURE="$RUNNER_TEMP/test.bae" RUNNER3653="$PWD/target/release/bae-aex-runner" RUST_BACKTRACE=1
{ uname -a; nproc; free -m; cat /sys/fs/cgroup/memory.max || true; } | tee results/machine.txt
for CASE in generate stopped live;do
  export CASE BAE_HOME="$RUNNER_TEMP/home-$CASE" BAE_TAKES_MEMORY_LOG="$RUNNER_TEMP/$CASE.log"
  mkdir -p "$BAE_HOME";touch "$BAE_TAKES_MEMORY_LOG"
  timeout 480 /usr/bin/time -v target/release/bae 2>&1 |tee "results/$CASE.txt"
  sort "$BAE_TAKES_MEMORY_LOG" |uniq -c |tee "results/pids-$CASE.txt"
done
