#!/bin/bash
# Called by a temporary GitHub Actions workflow. No application is run here.
set -euo pipefail
RUNNER_TEMP=$(cygpath -u "$RUNNER_TEMP")
GITHUB_WORKSPACE=$(cygpath -u "$GITHUB_WORKSPACE")
out="$RUNNER_TEMP/preview-inputs"
cert="$RUNNER_TEMP/preview-recipient.pem"
ssl="$(command -v openssl)"
test -x "$ssl" || ssl=openssl
printf 'local test' | "$ssl" cms -encrypt -binary -aes-256-cbc -outform DER "$cert" >/dev/null
mkdir "$out"
while read -r name rev <&3; do
    git cat-file -e "$rev^{commit}" 2>/dev/null || git fetch --no-tags --depth=1 origin "$rev"
    git switch --detach "$rev"
    test "$(git rev-parse HEAD)" = "$rev"
    git diff --exit-code HEAD
    test "$(rustc -V | cut -d" " -f2)" = 1.100.1
    export BAE_BUILD_SHA="$rev"
    echo "Compiling $name from $rev"
    test -z "${RUSTFLAGS:-}"
    cargo build --locked -p xtask
    target/debug/xtask.exe size --no-breakdown --json "$name.json" >"$RUNNER_TEMP/$name.log" 2>&1 || {
        tail -65 "$RUNNER_TEMP/$name.log"
        exit 1
    }
    tail -4 "$RUNNER_TEMP/$name.log"
    exe=target/release/bae.exe
    test -s target/release/bae-aex-runner.exe
    python -c "import json,sys,pathlib; x=json.load(open(sys.argv[1])); assert x['version']=='0.2.19' and x['pass'] and x['budget_bytes']==55574528 and x['built_bytes']==pathlib.Path('target/release/bae.exe').stat().st_size" "$name.json"
    mv "$name.json" "$out/"
    test "$(head -c 2 "$exe")" = MZ
    sha256sum "$exe" | cut -d' ' -f1 > "$out/$name.sha256"
    cat "$out/$name.sha256"
    echo "$rev" > "$out/$name.commit"
    gzip -c "$exe" | "$ssl" cms -encrypt -binary -aes-256-cbc -outform DER -out "$out/$name.cms" "$cert"
    git diff --exit-code HEAD
done 3< "$RUNNER_TEMP/preview-sources"
