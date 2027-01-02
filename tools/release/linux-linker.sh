#!/bin/sh
# Zig 0.17 rejects --icf=all. Keep Zig for native dependencies and let
# rustc's own ELF linker fold identical functions in the final executable.
set -eu
: "$BAE_LINUX_SYSROOT" "$BAE_LINUX_LLD"
unset SDKROOT MACOSX_DEPLOYMENT_TARGET LIBRARY_PATH
exec /usr/bin/clang --target=x86_64-unknown-linux-gnu \
    --sysroot="$BAE_LINUX_SYSROOT" --gcc-toolchain="$BAE_LINUX_SYSROOT/usr" \
    -fuse-ld="$BAE_LINUX_LLD" "$@"
