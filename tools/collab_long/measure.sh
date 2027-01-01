#!/bin/bash
set -euo pipefail
tool="$PWD/tools/collab_long"
gcc -O2 -Wall -Wextra -fPIC -shared "$tool/reads.c" -ldl -o "$RUNNER_TEMP/reads.so"
python3 "$tool/linux.py"
python3 "$tool/patch.py"
git diff --stat -- crates/bae-sync
git diff --exit-code -- crates/bae-sync/src/dir.rs crates/bae-sync/src/dir services/bae-hub
cargo test --locked -p bae-shell --lib --no-run --message-format json >compiled.json 2>build.log || {
    tail -12 build.log
    python3 -c 'import json; print("\n".join(x["message"]["rendered"] for x in map(json.loads,open("compiled.json")) if x.get("message",{}).get("level")=="error")[-4000:])'
    exit 1
}
test_bin=$(python3 -c 'import json; print(next(x["executable"] for x in map(json.loads,open("compiled.json")) if x.get("executable") and x["target"]["name"]=="bae_shell"))')
tail -3 build.log
df -h "$RUNNER_TEMP"
echo "$test_bin"
sha256sum "$tool"/{endurance.rs,ordinary.rs,relay.py,reads.c,reads.py}
export LONG=1
result=0
for name in hour_and_return everyday; do
    export CASE_NAME="$name"
    export BAE_HOME="$RUNNER_TEMP/portable-$name"
    trace="$RUNNER_TEMP/$name.bin"
    log="$name.log"
    timeout 2040 env LD_PRELOAD="$RUNNER_TEMP/reads.so" TRACE_FILE="$trace" "$test_bin" "document::endurance::$name" --exact --nocapture > "$log" 2>&1 || result=1
    tail -12 "$log"
    for i in 0 1; do sudo umount -l "$SMB_MOUNTS/$i" || true; done
    python3 "$tool/reads.py" "$log" "$trace" > "$name-reads.log" 2>&1 || result=1
    grep -E 'phase=(total|work|cut_12)' "$name-reads.log" || tail -8 "$name-reads.log"
    rm -f "$trace"
    grep -q '^CHECKED two' "$log" || result=1
done
exit "$result"
