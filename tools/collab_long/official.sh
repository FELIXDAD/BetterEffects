#!/usr/bin/env bash
set -euo pipefail
mkdir -p seeds
for n in 14 15; do
    mount="$RUNNER_TEMP/volume$n"
    export HOME="$RUNNER_TEMP/home$n" BAE_HOME="$RUNNER_TEMP/portable$n"
    mkdir -p "$mount" "$HOME" "$BAE_HOME"
    name=BAE-0.2.$n-aarch64-macos.dmg
    url="https://github.com/$GITHUB_REPOSITORY/releases/download/v0.2.$n"
    curl -fsSL --retry 2 "$url/$name" -o "$name"
    curl -fsSL "$url/SHA256SUMS.txt" | grep -F " $name" | shasum -a 256 -c -
    hdiutil attach -readonly -nobrowse -mountpoint "$mount" "$name"
    trap 'hdiutil detach "$mount"' EXIT
    exe=$(find "$mount" -type f -ipath "*/Contents/MacOS/bae" -print -quit)
    test -x "$exe"
    "$exe" --version | grep -F "0.2.$n"
    python3 tools/collab_long/official.py "$exe" "$n" "$1"
    hdiutil detach "$mount"
    trap - EXIT
done
