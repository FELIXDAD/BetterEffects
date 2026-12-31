#!/usr/bin/env bash
set -euo pipefail
mkdir -p evidence
cargo test --locked -p bae-shell --lib --no-run --message-format=json-render-diagnostics > "$RUNNER_TEMP/shell.jsonl"
exe=$(jq -r 'select(.target.name=="bae_shell" and .executable!=null)|.executable' "$RUNNER_TEMP/shell.jsonl" | tail -1)
test -x "$exe"
case_run(){
    timeout "$1" "$exe" "document::endurance::$2" --exact --nocapture --test-threads=1
}
rc=0
if [[ -f "$RUNNER_TEMP/Film.bae" ]]; then
    "$exe" "document::links::exit_after_sixty_checkpoints" --exact --nocapture --test-threads=1 2>&1 | tee evidence/close.log || rc=1
fi
if [[ -z "$FULL" ]]; then
    if HUB=1 PACE=1 case_run 120 deliberate_loss > evidence/negative.txt 2>&1; then
        echo 'A missing edit escaped detection'; exit 1
    fi
    cat evidence/negative.txt
    grep -q 'MISSING_EDIT 0 1' evidence/negative.txt
    grep -q '1 failed' evidence/negative.txt
    case_run 120 coordinates 2>&1 | tee evidence/coordinates.txt || rc=1
else
    export LONG=1
    mem=$(awk '/MemAvailable:/{print int($2/1024)}' /proc/meminfo)
    limit=$(cat /sys/fs/cgroup/memory.max || echo max)
    if [[ $limit != max ]] && ((limit/1048576<mem)); then mem=$((limit/1048576)); fi
    if ((mem<28672)); then big=335; else big=1331; fi
    echo "available_mib=$mem big_mib=$big" | tee evidence/memory.txt
fi
run(){
    local label=$1 t=$2 test=$3
    case_run "$t" "$test" 2>&1 | tee "evidence/$label.txt" || rc=1
    grep -q '1 passed' "evidence/$label.txt" || rc=1
}
for mode in hub folder; do
    if [[ $mode == hub ]]; then export HUB=1; else unset HUB; fi
    if [[ -z "$FULL" ]]; then
        PACE=1 run "$mode-hour" 180 hour_and_return
        run "$mode-join" 100 first_join
    else
        run "$mode-legacy" 125 legacy
        PACE=1 run "$mode-hour" 2100 hour_and_return
    fi
done
if [[ -n "$FULL" ]]; then
    for mode in hub folder; do
        if [[ $mode == hub ]]; then export HUB=1; else unset HUB; fi
        MIB=130 PACE=1 run "$mode-paced" 1300 first_join
        MIB=$big run "$mode-join" 1300 first_join
    done
fi
exit "$rc"
