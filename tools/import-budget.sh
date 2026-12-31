#!/usr/bin/env bash
set -euo pipefail
mkdir -p evidence
files=(crates/bae-model/src/{sublayer,stage}.rs crates/bae-sync/src/{lib,history,docs,threaded,session,transport}.rs)
git restore --source 866037137dd -- "${files[@]}"
python3 - <<'PY'
import subprocess,pathlib
p=pathlib.Path("crates/bae-sync/src/threaded.rs")
src=subprocess.check_output(['git','show','HEAD:'+str(p)],text=True)
a=src.index('    fn large_source(')
b=src.index('    #[test]\n    fn snapshot_work_prepares',a)
mark='    #[test]\n    fn a_snapshot_of_a_document'
p.write_text(p.read_text().replace(mark,src[a:b]+mark))
PY
rc=0
cargo test --locked -p bae-sync --lib snapshot_work_checks -- --nocapture 2>&1 |tee evidence/red.log && rc=1
grep -Eq '^test .* FAILED' evidence/red.log || rc=1
git restore -- "${files[@]}"
green(){
    local label=$1
    shift
    cargo test --locked -p bae-sync "$@" -- --nocapture 2>&1 |tee "evidence/$label.log" || rc=1
    grep -Eq 'test result: ok. [1-9]' "evidence/$label.log" || rc=1
}
green threads --lib threaded::tests
green restore --test retention replacing_a_baseline
green join --test segmented shallow
cargo clippy --locked -p bae-model -p bae-sync --all-targets -- -D warnings 2>&1 |tee evidence/lint.log || rc=1
exit "$rc"
