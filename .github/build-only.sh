#!/bin/bash
set -euo pipefail
tmp=$(cygpath -u "$RUNNER_TEMP")
out="$tmp/preview-inputs"
cert="$tmp/preview-recipient.pem"
patch="$tmp/preview.patch"
mkdir "$out"
printf 'preview' | openssl cms -encrypt -binary -aes-256-cbc -outform DER "$cert" >/dev/null
sha256sum "$patch" | cut -d' ' -f1 > "$out/patch.sha256"
while read -r name rev; do
    git switch --detach "$rev"
    test "$(git rev-parse HEAD)" = "$rev"
    git diff --exit-code HEAD
    git apply --index --whitespace=error-all "$patch"
    git diff --cached --check
    git diff --cached --stat
    export BAE_BUILD_SHA="$rev"
    echo "Compiling $name from $rev"
    cargo build --locked --release -p bae --bin bae >"$tmp/$name.log" 2>&1 || {
        tail -65 "$tmp/$name.log"
        exit 1
    }
    tail -4 "$tmp/$name.log"
    exe=target/release/bae.exe
    sha256sum "$exe" | cut -d' ' -f1 > "$out/$name.sha256"
    cat "$out/$name.sha256"
    echo "$rev" > "$out/$name.commit"
    gzip -c "$exe" | openssl cms -encrypt -binary -aes-256-cbc -outform DER -out "$out/$name.cms" "$cert"
    git apply --reverse --index "$patch"
    git diff --exit-code HEAD
done < "$tmp/preview-sources"
