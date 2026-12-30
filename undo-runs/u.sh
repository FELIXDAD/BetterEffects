# Linux 2: format, lint, renames and expressions, the panels
. undo-runs/head.sh
r cargo fmt --all --check | head -40
r cargo check -q --message-format short -p bae-model --all-targets || exit 0
t -p bae-motion --test two_people --test rename_expressions --test on_proposals --test agents_edit_parts --test take_over --test commands --test text
t -p bae-anim --test expressions --test shared_eval
t -p bae-ui
t -p bae-ui-motion --lib -- package_project collect_files
t -p bae-script
echo "### clippy"; cargo clippy -q --no-deps -p bae-model -p bae-agent -p bae-sync -p bae-motion -p bae-anim -p bae-ui -p bae-ui-motion -p bae-ui-collab -p bae-script -p bae-shell -p bae-package -p bae-host --all-targets --message-format short -- -D warnings 2>&1 | grep -E 'error|warning' | head -40; echo "### EXIT ${PIPESTATUS[0]}"
r cargo xtask schemas; git status --short | head -5
