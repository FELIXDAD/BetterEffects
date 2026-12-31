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
unset LONG PACE HUB MINI

run(){
    local label=$1 t=$2 test=$3
    case_run "$t" "$test" 2>&1 | tee "evidence/$label.txt" || rc=1
    grep -q '1 passed' "evidence/$label.txt" || rc=1
}
for mode in hub folder; do
    if [[ $mode == hub ]]; then export HUB=1; else unset HUB; fi
    run "$mode-legacy" 125 legacy
    PACE=1 run "$mode-hour" 240 hour_and_return
    MINI=1 MIB=6 run "$mode-mini" 190 first_join
    grep -q '^GATE .*receipts=both .*late=false' "evidence/$mode-mini.txt" || rc=1
done
grep -q '^GATE .*coverage=replaced receipts=both' evidence/folder-mini.txt || rc=1
exit "$rc"
