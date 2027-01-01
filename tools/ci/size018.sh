#!/usr/bin/env bash
set -euo pipefail
kit="$RUNNER_TEMP/size018"
out="$RUNNER_TEMP/report"
mkdir -p "$out" "$RUNNER_TEMP/programs" "$RUNNER_TEMP/home"
export BAE_HOME="$RUNNER_TEMP/home"
export RUSTC_WRAPPER="$kit/collect_map"
if [[ "$RUNNER_OS" = Windows ]]; then
    export RUSTC_WRAPPER="$(cygpath -m "$kit/collect_map.exe")"
else
    export RUSTFLAGS="--remap-path-prefix=$HOME/.cargo=/cargo --remap-path-prefix=$PWD=/bae --remap-path-prefix=$HOME=/home"
fi
for k in "$@"; do
    sha=$(awk -v k="$k" '$1==k{print $2}' "$kit/size018.tsv")
    test -n "$sha"
    git switch --quiet --detach "$sha"
    test "$(git rev-parse HEAD)" = "$sha"
    export BAE_BUILD_SHA="$sha"
    dest="$out/$k"
    mkdir -p "$dest"
    echo "$sha" > "$dest/commit"
    report="$dest/xtask.json"
    if [[ "$RUNNER_OS" = Windows ]]; then report=$(cygpath -m "$report"); fi
    echo "::group::release $k $sha"
    rm -f bae.map
    cargo xtask size --no-breakdown --json "$report" 2>&1 | tee "$dest/build.log" || test -s "$report"
    if [[ -s bae.map ]]; then mv bae.map "$dest/"; fi
    bin=$(jq -r .binary "$report")
    if [[ "$RUNNER_OS" = Windows ]]; then
        bin=$(cygpath -u "$bin")
        runner="$(dirname "$bin")/bae-aex-runner.exe"
        test "$(wc -c < "$bin" | tr -d ' ')" = "$(jq -r .bytes "$report")"
        if [[ "$k" = base || "$k" = io || "$k" = labels ]]; then
            mkdir -p "$RUNNER_TEMP/programs/$k"
            cp "$bin" "$runner" "$RUNNER_TEMP/programs/$k/"
        fi
    else
        test "$(uname -m)" = arm64
        cargo xtask dist --no-build --official > "$dest/dist.log" 2>&1 || { tail -32 "$dest/dist.log"; exit 1; }
        app=$(find target/dist -mindepth 2 -maxdepth 2 -name BAE.app -type d | head -1)
        codesign --verify --deep --strict "$app"
        bin="$app/Contents/MacOS/bae"
        runner="$app/Contents/MacOS/bae-aex-runner"
        codesign -dvvv "$bin" > "$dest/signature" 2>&1
        grep -q '^Page size=16384' "$dest/signature"
        otool -l "$bin" > "$dest/sections"
        if [[ "$k" = sdk20 || "$k" = sdk29 ]]; then
            mkdir -p "$RUNNER_TEMP/sdk-pairs"
            cp target/dist/*.dmg "$RUNNER_TEMP/sdk-pairs/$k.dmg"
        fi
    fi
    grep -aFq "$sha" "$bin"
    n=$(wc -c < "$bin" | tr -d ' ')
    r=$(wc -c < "$runner" | tr -d ' ')
    if [[ "$RUNNER_OS" = Windows ]]; then
        sha256sum "$bin" "$runner" > "$dest/hash"
    else
        shasum -a 256 "$bin" "$runner" > "$dest/hash"
    fi
    echo "::endgroup::"
    printf "%s\t%s\t%s\t%s\t%s\n" "$k" "$sha" "$n" "$r" "$(jq -r .bytes "$report")" | tee -a "$out/bytes.tsv" "$GITHUB_STEP_SUMMARY"
    df -h .
done
