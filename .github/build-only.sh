#!/bin/bash
# Called by a temporary GitHub Actions workflow. No application is run here.
set -euo pipefail
out="$RUNNER_TEMP/preview-inputs"
cert="$RUNNER_TEMP/preview-recipient.pem"
patch="$RUNNER_TEMP/preview.patch"
ssl="$(brew --prefix openssl@3)/bin/openssl"
test -x "$ssl" || ssl=openssl
printf 'local test' | "$ssl" cms -encrypt -binary -aes-256-cbc -outform DER "$cert" >/dev/null
mkdir "$out"
export CARGO_TARGET_DIR="$GITHUB_WORKSPACE/target"
shasum -a 256 "$patch" | cut -d' ' -f1 > "$out/patch.sha256"
while read -r name rev; do
    git cat-file -e "$rev^{commit}" 2>/dev/null || git fetch --no-tags --depth=1 origin "$rev"
    git switch --detach "$rev"
    test "$(git rev-parse HEAD)" = "$rev"
    git diff --exit-code HEAD
    export BAE_BUILD_SHA="$rev"
    echo "Measuring unmodified release build $name $rev"
    cargo build --locked --release -p bae --bin bae >"$RUNNER_TEMP/$name-size.log" 2>&1 || {
        tail -40 "$RUNNER_TEMP/$name-size.log"
        exit 1
    }
    plain="$CARGO_TARGET_DIR/release/bae"
    test "$(lipo -archs "$plain")" = arm64
    stat -f%z "$plain" > "$out/$name.bytes"
    shasum -a 256 "$plain" | cut -d' ' -f1 > "$out/$name.plain"
    echo "$name bytes $(cat "$out/$name.bytes")"
    git apply --index --whitespace=error-all "$patch"
    git diff --cached --check
    git diff --cached --stat
    export BAE_BUILD_SHA="$rev"
    echo "Compiling $name from $rev"
    cargo build --locked --release -p bae --bin bae >"$RUNNER_TEMP/$name.log" 2>&1 || {
        tail -65 "$RUNNER_TEMP/$name.log"
        exit 1
    }
    tail -4 "$RUNNER_TEMP/$name.log"
    exe="$CARGO_TARGET_DIR/release/bae"
    test "$(lipo -archs "$exe")" = arm64
    shasum -a 256 "$exe" | cut -d' ' -f1 > "$out/$name.sha256"
    cat "$out/$name.sha256"
    echo "$rev" > "$out/$name.commit"
    gzip -c "$exe" | "$ssl" cms -encrypt -binary -aes-256-cbc -outform DER -out "$out/$name.cms" "$cert"
    git apply --reverse --index "$patch"
    git diff --exit-code HEAD
done < "$RUNNER_TEMP/preview-sources"
