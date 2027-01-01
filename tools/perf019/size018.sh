#!/usr/bin/env bash
set -euo pipefail
kit="$RUNNER_TEMP/perf019"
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
    sha=$(awk -v k="$k" '$1==k{print $2}' "$kit/pair.tsv")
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
        python "$kit/skin018_lines.py" "$dest" "${bin%.exe}.pdb" || echo "source table unavailable"
    else
        python "$kit/dwarf.py" "$dest" "$bin" || echo "source table unavailable"
    fi
    if [[ "$RUNNER_OS" = Windows ]]; then
        bin=$(cygpath -u "$bin")
        runner="$(dirname "$bin")/bae-aex-runner.exe"
        test "$(wc -c < "$bin" | tr -d ' ')" = "$(jq -r .bytes "$report")"
        if [[ "$k" = base || "$k" = after ]]; then
            mkdir -p "$RUNNER_TEMP/programs/$k"
            cp "$bin" "$runner" "$RUNNER_TEMP/programs/$k/"
        fi
    else
        test "$(uname -m)" = arm64
        # Sign scratch files only, with the same page size as xtask size.
        tmp="$RUNNER_TEMP/measure"
        mkdir -p "$tmp"
        cp "$bin" "$(dirname "$bin")/bae-aex-runner" "$tmp/"
        bin="$tmp/bae"
        runner="$tmp/bae-aex-runner"
        for file in "$bin" "$runner"; do
            codesign -f -s - --pagesize 16384 "$file"
            codesign --verify --strict "$file"
        done
        test "$(wc -c < "$bin" | tr -d ' ')" = "$(jq -r .bytes "$report")"
        mkdir -p "$RUNNER_TEMP/programs/$k"
        cp "$bin" "$runner" "$RUNNER_TEMP/programs/$k/"
        codesign -dvvvv "$bin" > "$dest/signature" 2>&1
        cat "$dest/signature"
        otool -l "$bin" > "$dest/sections"
    fi
    python -c 'from pathlib import Path;import sys; assert sys.argv[2].encode() in Path(sys.argv[1]).read_bytes()' "$bin" "$sha"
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
