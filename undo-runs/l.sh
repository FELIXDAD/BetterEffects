# the packaging fix alone on next/0.2.11
. undo-runs/head.sh
r cargo fmt --all --check | head
echo "### all of it compiles"; cargo check -q --keep-going --message-format short -p bae-model -p bae-package -p bae-host -p bae-agent -p bae-sync -p bae-motion -p bae-ui-motion -p bae-ui-collab --all-targets 2>&1 | grep -E 'error|warning: unused' | head -40; e=${PIPESTATUS[0]}; echo "### EXIT $e"; [ $e = 0 ] || exit 0
t -p bae-package
t -p bae-model
t -p bae-host --lib
t -p bae-ui-motion --lib -- package_project collect_files
echo "### clippy"; cargo clippy -q --no-deps -p bae-model -p bae-package -p bae-host -p bae-ui-motion --all-targets --message-format short -- -D warnings 2>&1 | grep -E 'error|warning' | head -20; echo "### EXIT ${PIPESTATUS[0]}"
r cargo xtask schemas
# the keyframe fix alone on next/0.2.11, and that its test fails without it
echo "### SECOND: the keyframe fix"; git fetch -q origin MilanoFelix/keyframe-stays-away && git checkout -q -f FETCH_HEAD && git log -1 --format='%s'
r cargo fmt --all --check | head
git show HEAD~1:crates/bae-model/src/whole.rs > crates/bae-model/src/whole.rs
echo "### without the fix (has to fail)"; cargo test -q -p bae-model --test stage a_keyframe_an_agent 2>&1 | grep -E "^test result|left:|right:|panicked" | cut -c1-200
git checkout -q -f HEAD -- crates/bae-model/src/whole.rs; touch crates/bae-model/src/whole.rs
t -p bae-model
t -p bae-agent
t -p bae-motion --test two_people --test on_proposals --test agents_edit_parts --test take_over
t -p bae-sync --lib
echo "### clippy"; cargo clippy -q --no-deps -p bae-model --all-targets --message-format short -- -D warnings 2>&1 | grep -E 'error|warning' | head -20; echo "### EXIT ${PIPESTATUS[0]}"
