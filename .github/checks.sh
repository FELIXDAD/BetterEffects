#!/bin/bash
set -euo pipefail
tmp="$RUNNER_TEMP/pair"
mkdir -p "$tmp/mount"
asset=BAE-0.2.17-aarch64-macos.dmg
gh release download v0.2.17 -R "$GITHUB_REPOSITORY" -p "$asset" -D "$tmp"
echo "7a3b6a4f9a4123bc70d0c168779162507a36a80f578f06a748e3cfa382465d87  $tmp/$asset" | shasum -c -a 256
hdiutil attach -nobrowse -readonly -mountpoint "$tmp/mount" "$tmp/$asset" >"$tmp/attach"
ditto "$tmp/mount/BAE.app" "$tmp/BAE.app"
hdiutil detach "$tmp/mount"
codesign --verify --deep --strict "$tmp/BAE.app"
test "$(git rev-parse HEAD^)" = "$BAE_BUILD_SHA"
git diff --exit-code HEAD^ HEAD -- apps crates Cargo.toml Cargo.lock
rustup toolchain install || rustup show
cargo build --locked --release -p bae -p bae-aex-runner >"$tmp/compile.log" 2>&1 || { tail -25 "$tmp/compile.log"; exit 1; }
tail -2 "$tmp/compile.log"
