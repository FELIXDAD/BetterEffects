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
git show b212c7d591a -- crates/bae-model/src/project/{contents,compact}.rs |git apply -R
red stamp cargo test --locked -p bae-model --lib saving_after_our_cut
git restore -- crates/bae-model/src/project/{contents,compact}.rs
green stamp cargo test --locked -p bae-model --lib saving_after_our_cut
git show 30669363178 -- crates/bae-model/src/sublayer.rs crates/bae-sync/src/{history,lines}.rs |git apply -R
red views cargo test --locked -p bae-sync --test retention retained_checkpoints_survive
git restore -- crates/bae-model/src/sublayer.rs crates/bae-sync/src/{history,lines}.rs
green views cargo test --locked -p bae-sync --test retention retained_checkpoints_survive
green bytes cargo test --locked -p bae-model --test loro_bytes
green clocks cargo test --locked -p bae-sync --lib busy_log_defers
cargo clippy --locked -p bae-model -p bae-sync -p bae-shell --all-targets -- -D warnings 2>&1 |tee evidence/lint.log || rc=1
git restore --source 3e56408e4a6 -- apps/bae/src/document/links.rs apps/bae/src/document/put_away.rs
sed -i '/self.closing.reopened(path);/d' apps/bae/src/document.rs
git show 5dd4f3aa319 -- apps/bae/src/document/links.rs |git apply
red close cargo test --locked -p bae-shell --lib exit_leaves_only
git restore -- apps/bae/src/document.rs apps/bae/src/document/{links,put_away}.rs
green close cargo test --locked -p bae-shell --lib -- exit_leaves_only reopening_cancels_the_cleanup
# Exercise the exact vendored regression without pulling all upstream dev dependencies.
python3 - <<'PY'
from pathlib import Path
p=Path('vendor/loro-internal/src/oplog/change_store.rs')
s=p.read_text()
a=s.index('    fn continuously_extended_tail_flushes_on_third_collision()')
b=s.index('\n    }',a)+6
with Path('vendor/loro-internal/src/lib.rs').open('a') as f:
    f.write('\n#[doc(hidden)] pub '+s[a:b].strip().replace('let doc =','use crate::cursor::PosType; let doc =',1).replace('ExportMode::Snapshot','crate::loro::ExportMode::Snapshot')+'\n')
Path('crates/bae-model/tests/busy_tail.rs').write_text('#[test] fn tail(){loro_internal::continuously_extended_tail_flushes_on_third_collision();}\n')
PY
green tail cargo test --locked -p bae-model --test busy_tail
git restore -- vendor/loro-internal/src/lib.rs
exit "$rc"
