#!/bin/bash
set -euo pipefail
source .github/functions.sh
export BAE_HOME="$(cygpath -aw "$RUNNER_TEMP/empty-undo")"
mkdir -p "$RUNNER_TEMP/empty-undo"
file=apps/bae/src/acceptance/script_services.rs
printf '\n' >> "$file"
cat .github/red-undo.rs >> "$file"
test_case undo bae-shell lib a_standalone_user_script_undoes_the_previous_step
git restore "$file"
