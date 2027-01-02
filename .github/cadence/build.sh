#!/bin/bash
set -euo pipefail
tmp=$RUNNER_TEMP/cadence
suffix=''
if [[ $RUNNER_OS == Windows ]]; then
    tmp=$(cygpath -u "$tmp")
    suffix='.exe'
fi
for name in base next; do
    rev=$(cat "$tmp/$name.rev")
    git switch --detach "$rev"
    git diff --exit-code HEAD
    python3 -IB "$tmp/instrument.py"
    export BAE_BUILD_SHA="$rev"
    echo "Building $name at $rev with system presentation timestamps"
    cargo build --locked --release -p bae --bin bae >"$tmp/$name.log" 2>&1 || {
        tail -65 "$tmp/$name.log"
        exit 1
    }
    tail -3 "$tmp/$name.log"
    mkdir "$tmp/$name"
    cp "target/release/bae$suffix" "$tmp/$name/"
    git restore --source=HEAD -- apps/bae/src/shell/mod.rs vendor/wgpu-hal/src/lib.rs vendor/wgpu-hal/src/dx12/mod.rs vendor/wgpu-hal/src/metal/mod.rs
    rm vendor/wgpu-hal/src/cadence.rs
    git diff --exit-code HEAD
done
python3 -I -B -X utf8 -u "$tmp/pair.py"
