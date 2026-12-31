#!/usr/bin/env bash
set -euo pipefail
mkdir -p packages
export BAE_HOME="$RUNNER_TEMP/portable"
cargo xtask dist
cargo build --locked --release -p bae-hub
if [[ "$RUNNER_OS" == macOS ]]; then
    bin=target/release/bae
    hub=target/release/bae-hub
    codesign --verify --deep --strict "target/dist/BAE-$BUILD_VERSION-aarch64-macos/BAE.app"
    cp "target/dist/BAE-$BUILD_VERSION-aarch64-macos.dmg" packages/
    tar -C target/release -czf "$PWD/packages/bae-hub-aarch64-macos.tar.gz" bae-hub
else
    bin=target/release/bae.exe
    hub=target/release/bae-hub.exe
    cp "target/dist/BAE-$BUILD_VERSION-x86_64-windows.zip" "$hub" packages/
    unzip -tq "packages/BAE-$BUILD_VERSION-x86_64-windows.zip"
fi
"$bin" --version | grep -F "$BUILD_VERSION"
"$hub" --version | grep -F "$BUILD_VERSION"
wc -c "$bin" "$hub"
cd packages
echo "$GITHUB_SHA" > revision.txt
if [[ "$RUNNER_OS" == macOS ]]; then
    shasum -a 256 *.dmg *.tar.gz | tee SHA256SUMS.txt
else
    sha256sum *.zip *.exe | tee SHA256SUMS.txt
fi
