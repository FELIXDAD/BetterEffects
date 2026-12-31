#!/usr/bin/env bash
set -euo pipefail
mkdir -p evidence
git rev-parse 7623d141d53 > evidence/revision.txt
rm crates/bae-sync/examples/probe_cut.rs services/bae-hub/examples/history_probe.rs crates/bae-sync/tests/shallow_probe.rs
python3 tools/collab_long/linux.py
rc=0
red(){
    local label=$1
    shift
    if "$@" 2>&1 |tee "evidence/red-$label.log"; then rc=1; else
        grep -q '^test .* FAILED' "evidence/red-$label.log" || rc=1
    fi
}
green(){
    local label=$1
    shift
    "$@" 2>&1 |tee "evidence/$label.log" || rc=1
    grep -Eq 'test result: ok. [1-9]' "evidence/$label.log" || rc=1
}
cargo clippy --locked -p bae-model -p bae-sync --all-targets -- -D warnings 2>&1 |tee evidence/lint.log || rc=1
# Native CEP and menu callers do not exist on this headless host.
cargo clippy --locked -p bae-shell --all-targets -- -D warnings -A dead-code -A unused-imports 2>&1 |tee evidence/lint-shell.log || rc=1
git restore --source 3e56408e4a6 -- apps/bae/src/document/links.rs apps/bae/src/document/put_away.rs
sed -i '/self.closing.reopened(path);/d' apps/bae/src/document.rs
git show 5dd4f3aa319 -- apps/bae/src/document/links.rs |git apply
red close cargo test --locked -p bae-shell --lib exit_leaves_only
git restore -- apps/bae/src/document.rs apps/bae/src/document/{links,put_away}.rs
green close cargo test --locked -p bae-shell --lib -- exit_leaves_only reopening_cancels_the_cleanup
exit "$rc"
