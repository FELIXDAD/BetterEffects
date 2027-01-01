#!/bin/bash
set -euo pipefail
out="$RUNNER_TEMP/measurements"
cert="$RUNNER_TEMP/recipient.pem"
mkdir "$out"
ssl="$(brew --prefix openssl@3)/bin/openssl"
test -x "$ssl" || ssl=openssl
printf 'local test' | "$ssl" cms -encrypt -binary -aes-256-cbc -outform DER "$cert" >/dev/null
export CARGO_TARGET_DIR="$GITHUB_WORKSPACE/target"
export BAE_HOME="$RUNNER_TEMP/isolated"
# One checkout, one Cargo directory. Build from the two unmodified commits.
for version in dev base; do
  rev="$DEV"
  if [[ "$version" = base ]]; then rev="$BASE"; fi
  git switch --detach "$rev"
  test "$(git rev-parse HEAD)" = "$rev"
  git diff --exit-code HEAD
  export BAE_BUILD_SHA="$rev"
  git rev-parse HEAD > "$out/$version.commit"
  cargo build --locked --release -p bae -p bae-aex-runner > "$RUNNER_TEMP/$version.log" 2>&1 || {
    tail -40 "$RUNNER_TEMP/$version.log"
    exit 1
  }
  tail -4 "$RUNNER_TEMP/$version.log"
  cd "$CARGO_TARGET_DIR/release"
  ./bae --version | tee "$out/$version.version"
  test -s "$out/$version.version"
  for bin in bae bae-aex-runner; do
    test "$(lipo -archs "$bin")" = arm64
    shasum -a 256 "$bin" >>"$out/$version.sha256"
    gzip -c "$bin" | "$ssl" cms -encrypt -binary -aes-256-cbc -outform DER -out "$out/$version.$bin.cms" "$cert"
  done
  cat "$out/$version.sha256"
  cd "$GITHUB_WORKSPACE"
done
test "$(head -1 "$out/dev.sha256")" != "$(head -1 "$out/base.sha256")"
