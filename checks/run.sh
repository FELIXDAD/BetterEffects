set -euo pipefail
export BAE_GPU_BACKEND=vulkan BAE_REQUIRE_GPU=1 XDG_RUNTIME_DIR="$RUNNER_TEMP"
{
 uname -a; nproc; free -m; cat /sys/fs/cgroup/memory.max || true; df -h .; du -sh target
} | tee results/machine.txt
one() {
    local file="$RUNNER_TEMP/fixture-$1"
    mkdir -p "$file"
    export MIB="$1" FIXTURE="$file/mask.$2" BAE_HOME="$file/home"
    mkdir -p "$BAE_HOME"
    local status=0
    for CASE in generate measure; do
      export CASE
      timeout 1800 /usr/bin/time -v target/release/bae 2>&1 |tee "results/$1-$CASE.txt" || { status=1;break; }
    done
    du -ah "$file"|tail -20
    rm -rf "$file"
    return "$status"
}
unset LONG
one 2 bae
export LONG=1
rc=0
one 335 bae || rc=1
one 1331 bae || rc=1
one aep aep || rc=1
exit "$rc"
