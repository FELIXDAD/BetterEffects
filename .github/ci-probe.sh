#!/bin/bash
set -euo pipefail
probe="$RUNNER_TEMP/probe"
mkdir -p "$probe/examiner"
cp .github/honest-probe.rs "$probe/lib.rs"
cp crates/bae-aex-runner/examples/examiner/log.rs "$probe/examiner/"
cp rust-toolchain.toml "$probe/"
printf '[package]\nname = "honest_probe"\nversion = "0.0.0"\nedition = "2024"\n[lib]\ncrate-type = ["cdylib"]\npath = "lib.rs"\n[dependencies]\nafter-effects-sys = "=0.4.0"\n[profile.dev]\ndebug = false\nstrip = true\n[workspace]\n' > "$probe/Cargo.toml"
cargo build --manifest-path "$probe/Cargo.toml"
rustup target add aarch64-apple-darwin
python3 -m pip install -q --break-system-packages ziglang cargo-zigbuild
(cd "$probe" && cargo zigbuild --target aarch64-apple-darwin)
cp "$probe/target/aarch64-apple-darwin/debug/libhonest_probe.dylib" results/
sha256sum results/*.dylib
