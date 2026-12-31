#!/bin/bash
set -euo pipefail
mkdir -p results
gzip -dc crates/bae-interop-ae/tests/aep/eyes.aep.gz > measured/eyes.aep
case "$1" in
  progress)
    python -u .github/ci-progress.py 2>&1 | tee results/ui-progress.txt
    ;;
  startup)
    cp .github/idle-probe.rs crates/bae-aex-runner/examples/script_answers.rs
    printf '\n[[example]]\nname = "script_answers"\ncrate-type = ["cdylib"]\n' >> crates/bae-aex-runner/Cargo.toml
    cargo build --locked -p bae-aex-runner --example script_answers
    python -u .github/ci-script-check.py 2>&1 | tee results/ui-startup.txt
    ;;
  before|js|group)
    export BAE_AEX_RUNNER="$(cygpath -aw measured/stack/bae-aex-runner.exe)"
    export BAE_TEST_PRESET_LOG="$(cygpath -aw "results/preset-$1.txt")"
    plugin=measured/js.dll
    if [[ "$1" == group ]]; then
      plugin=measured/group.dll
      export BAE_TEST_GROUP_BAR=1
      unset BAE_TEST_PRESET_LOG
    fi
    cp .github/sdk_group.py tools/windows/sdk_group.py
    python -u tools/windows/sdk_group.py "measured/stack/bae.exe" "results/ui-$1" measured/eyes.aep --plugin "$plugin" 2>&1 | tee "results/ui-$1.txt"
    if [[ "$1" == before ]]; then
      grep -F 'throw 1 ' results/preset-before.txt
    elif [[ "$1" == js ]]; then
      grep -Fx 'throw 0 true true' results/preset-js.txt
      grep -Fx 'next 0 true true' results/preset-js.txt
    fi
    ;;
  menus)
    python -u .github/ci-own-menu.py 2>&1 | tee results/own-menu.txt
    ;;
  handled|keys)
    python -u .github/ci-input.py "$1" 2>&1 | tee "results/ui-$1.txt"
    ;;
esac
