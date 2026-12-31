#!/usr/bin/env bash
set -euo pipefail
mkdir -p evidence
git rev-parse HEAD | tee evidence/revision.txt
cargo test --locked -p bae-shell --lib --no-run --message-format=json-render-diagnostics > "$RUNNER_TEMP/shell.jsonl"
exe=$(jq -r 'select(.target.name=="bae_shell" and .executable!=null)|.executable' "$RUNNER_TEMP/shell.jsonl" | tail -1)
test -x "$exe"
unset HUB LONG PACE MINI
rc=0
run(){
    local label=$1 t=$2 log="evidence/$1.txt"
    timeout "$t" "$exe" document::endurance::first_join --exact --nocapture --test-threads=1 2>&1 | tee "$log" || rc=1
    grep -q '^GATE .*receipts=both .*late=false' "$log" && grep -q '^COMPARE ' "$log" && grep -q '1 passed' "$log" || rc=1
}
mem=$(awk '/MemAvailable:/{print int($2/1024)}' /proc/meminfo)
limit=$(cat /sys/fs/cgroup/memory.max || echo max)
if [[ $limit != max ]]; then
    used=$(cat /sys/fs/cgroup/memory.current)
    if (((limit-used)/1048576<mem)); then mem=$(((limit-used)/1048576)); fi
fi
if ((mem<28672)); then big=335; else big=1331; fi
echo "available_mib=$mem big_mib=$big mini=$MINI_RUN" | tee evidence/memory.txt
for mode in folder hub; do
    if [[ $mode == hub ]]; then export HUB=1; else unset HUB; fi
    if [[ $MINI_RUN == true ]]; then
        MIB=6 MINI=1 run "$mode-mini" 190
    else
        LONG=1 MIB=$big run "$mode-join" 2400
        LONG=1 MIB=130 PACE=1 run "$mode-paced" 2400
    fi
done
# Even if the largest case cannot fit a snapshot, require an actual log replacement.
grep -q '^GATE .*coverage=replaced receipts=both' evidence/folder-*.txt || rc=1
exit "$rc"
