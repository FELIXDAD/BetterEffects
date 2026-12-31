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
MIB=32 run folder-32 240
grep -q '^GATE .*coverage=replaced receipts=both' evidence/folder-32.txt || rc=1
exit "$rc"
