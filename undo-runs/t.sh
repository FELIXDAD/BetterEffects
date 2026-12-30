# Linux 1: the model, agents, sharing; what undo costs
. undo-runs/head.sh
r cargo check -q --message-format short -p bae-model --all-targets || exit 0
t -p bae-model
t -p bae-package
t -p bae-host --lib -- file_error files
t -p bae-agent
t -p bae-sync
# what it costs: against plain next/0.2.9, on this machine, by turns
if [ ! -d /tmp/base ]; then git fetch -q --depth 1 origin next/0.2.9:refs/tmp/base && git worktree add -q -f --detach /tmp/base refs/tmp/base; fi
cp undo-runs/undo_cost.rs crates/bae-model/tests/; cp undo-runs/undo_cost.rs /tmp/base/crates/bae-model/tests/
( cd /tmp/base && CARGO_TARGET_DIR=/tmp/base/target cargo test -q --release --no-run -p bae-model --test undo_cost 2>&1 | grep -E '^error' )
cargo test -q --release --no-run -p bae-model --test undo_cost 2>&1 | grep -E '^error' -A5
for i in 1 2; do echo "### cost new $i"; cargo test -q --release -p bae-model --test undo_cost -- --nocapture 2>&1 | grep COST
  echo "### cost plain 0.2.9 $i"; ( cd /tmp/base && CARGO_TARGET_DIR=/tmp/base/target cargo test -q --release -p bae-model --test undo_cost -- --nocapture 2>&1 | grep COST ); done
rm -f crates/bae-model/tests/undo_cost.rs
