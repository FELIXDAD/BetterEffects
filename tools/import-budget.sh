#!/usr/bin/env bash
set -euo pipefail
mkdir -p evidence
git restore --source 7623d141d53 -- crates/bae-model/src/parts.rs crates/bae-sync/src/session.rs vendor/loro-internal/src/{encoding.rs,oplog/change_store.rs}
python3 - <<'PY'
import subprocess,pathlib
for f,test,after in [('crates/bae-model/src/parts.rs','large_values_bound','    /// An update of two people'),('crates/bae-sync/src/session.rs','a_budget_yields','    /// One import, one event')]:
    p=pathlib.Path(f)
    src=subprocess.check_output(['git','show','HEAD:'+f],text=True)
    start=src.index('    #[test]\n    fn '+test)
    p.write_text(p.read_text().replace(after,src[start:src.index(after,start)]+after))
PY
rc=0
for check in 'bae-model large_values_bound' 'bae-sync a_budget_yields'; do
    set -- $check
    cargo test --locked -p "$1" --lib "$2" -- --nocapture 2>&1 | tee "evidence/red-$1.log" && rc=1
    grep -Eq '^test .* FAILED' "evidence/red-$1.log" || rc=1
done
git restore -- crates/bae-model/src/parts.rs crates/bae-sync/src/session.rs vendor/loro-internal/src/{encoding.rs,oplog/change_store.rs}
for check in 'bae-model parts::tests' 'bae-sync session::tests'; do
    set -- $check
    cargo test --locked -p "$1" --lib "$2" -- --nocapture 2>&1 | tee "evidence/$1.log" || rc=1
    grep -Eq 'test result: ok. [1-9]' "evidence/$1.log" || rc=1
done
cargo clippy --locked -p bae-model -p bae-sync --all-targets -- -D warnings 2>&1 | tee evidence/clippy.log || rc=1
exit "$rc"
