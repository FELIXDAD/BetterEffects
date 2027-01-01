#!/bin/bash
set -euo pipefail
test "$(uname -m)" = arm64
mkdir -p inventory
check_registration() {
    local tag=$1 rev=$2
    git restore --source="$rev" --worktree -- crates apps tools docs Cargo.toml Cargo.lock
    cat .github/registry.rs >> crates/bae-aex/src/catalog.rs
    if [[ $tag == after ]]; then
        sed 's@// reported-version@version: None,@' .github/installed.rs >> crates/bae-aex-runner/src/main.rs
    else
        cat .github/installed.rs >> crates/bae-aex-runner/src/main.rs
    fi
    sed -i '' '/^\[profile.dev.package."\*"\]/{n;s/opt-level = 2/opt-level = 0/;}' Cargo.toml
    cargo test --locked -p bae-aex-runner --bin bae-aex-runner --message-format=json \
        -- --exact registered_replacement_from_the_selected_file --nocapture \
        > "$RUNNER_TEMP/$tag.jsonl" 2> "$RUNNER_TEMP/$tag.log" || {
            tail -8 "$RUNNER_TEMP/$tag.log"
            python3 -c 'import json,sys
for s in open(sys.argv[1]):
 if s.startswith("{"):
  msg=json.loads(s).get("message",{})
  if msg.get("level")=="error": print(msg.get("rendered",""))' "$RUNNER_TEMP/$tag.jsonl" | tail -25
            tail -9 "$RUNNER_TEMP/$tag.jsonl" |cut -c1-202
            exit 1
        }
    grep '1 passed; 0 failed;' "$RUNNER_TEMP/$tag.jsonl"
    python3 - "$RUNNER_TEMP/$tag.jsonl" "$rev" <<'PY'
import json,shutil,sys
entries=[json.loads(line) for line in open(sys.argv[1]) if line.startswith('{')]
tests=[t['executable'] for t in entries if t.get('executable') and t['profile']['test'] and t['target']['name']=='bae-aex-runner']
assert len(tests)==1
shutil.copyfile(tests[0], 'inventory/registry-'+sys.argv[2]+'.test')
PY
}
check_registration before 470cac5241151b5a0709af4b228e890451cce9b5
check_registration after 5dc5e6516a9522b4398759135d667b3557396ff7
(cd inventory && shasum -a 256 *.test > SHA256SUMS)
