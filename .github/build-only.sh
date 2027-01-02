#!/bin/bash
# Called by a temporary GitHub Actions workflow. No application is run here.
set -euo pipefail
RUNNER_TEMP=$(cygpath -u "$RUNNER_TEMP")
GITHUB_WORKSPACE=$(cygpath -u "$GITHUB_WORKSPACE")
out="$RUNNER_TEMP/preview-inputs"
cert="$RUNNER_TEMP/preview-recipient.pem"
patch="$RUNNER_TEMP/preview.patch"
ssl="$(command -v openssl)"
test -x "$ssl" || ssl=openssl
printf 'local test' | "$ssl" cms -encrypt -binary -aes-256-cbc -outform DER "$cert" >/dev/null
mkdir "$out"
export CARGO_TARGET_DIR="$(cygpath -m "$GITHUB_WORKSPACE/target")"
sha256sum "$patch" | cut -d' ' -f1 > "$out/patch.sha256"
while read -r name rev <&3; do
    git cat-file -e "$rev^{commit}" 2>/dev/null || git fetch --no-tags --depth=1 origin "$rev"
    git switch --detach "$rev"
    test "$(git rev-parse HEAD)" = "$rev"
    git diff --exit-code HEAD
    git apply --index --whitespace=error-all "$patch"
    git diff --cached --check
    git diff --cached --stat
    test "$(rustc -V | cut -d" " -f2)" = 1.100.1
    export BAE_BUILD_SHA="$rev"
    echo "Compiling $name from $rev"
    cargo build --locked --release -p bae --bin bae >"$RUNNER_TEMP/$name.log" 2>&1 || {
        tail -65 "$RUNNER_TEMP/$name.log"
        exit 1
    }
    tail -4 "$RUNNER_TEMP/$name.log"
    exe="$CARGO_TARGET_DIR/release/bae.exe"
    test "$(head -c 2 "$exe")" = MZ
    sha256sum "$exe" | cut -d' ' -f1 > "$out/$name.sha256"
    cat "$out/$name.sha256"
    echo "$rev" > "$out/$name.commit"
    gzip -c "$exe" | "$ssl" cms -encrypt -binary -aes-256-cbc -outform DER -out "$out/$name.cms" "$cert"
    git apply --reverse --index "$patch"
    git diff --exit-code HEAD
done 3< "$RUNNER_TEMP/preview-sources"
