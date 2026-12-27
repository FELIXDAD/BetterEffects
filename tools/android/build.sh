#!/usr/bin/env bash
# The APK of one processor:
#   tools/android/build.sh <aarch64|x86_64> [<folder with the licences of what is in it>]
# `cargo xtask dist --target aarch64-linux-android` runs this. Needs what docs/BUILDING.md says.
set -euo pipefail
arch="${1:?aarch64 or x86_64}"
root="$(cd "$(dirname "$0")/../.." && pwd)"
source "$root/tools/android/env.sh" "$arch"
cd "$root"
cargo build --release --locked -p bae-android --target "$RUST_TARGET"
bash tools/android/package.sh "$arch" "${2:-}"
