#!/bin/bash
set -euo pipefail
probe="$RUNNER_TEMP/light_history"
mkdir -p "$probe/examiner" results
cp .github/light_history.rs "$probe/lib.rs"
cp crates/bae-aex-runner/examples/examiner/log.rs "$probe/examiner/"
cp rust-toolchain.toml "$probe/"
printf '[package]\nname = "light_history"\nversion = "0.0.0"\nedition = "2024"\n[lib]\ncrate-type = ["cdylib"]\npath = "lib.rs"\n[[bin]]\nname = "flags"\npath = "flags.rs"\n[dependencies]\nafter-effects-sys = "=0.4.0"\n[profile.dev]\ndebug = false\nstrip = true\n[workspace]\n' > "$probe/Cargo.toml"
printf 'use after_effects_sys as ae;\nfn main(){println!("{} {}", ae::PF_OutFlag_WIDE_TIME_INPUT | ae::PF_OutFlag_I_USE_SHUTTER_ANGLE, ae::PF_OutFlag2_SUPPORTS_SMART_RENDER | ae::PF_OutFlag2_I_USE_3D_LIGHTS);}\n' > "$probe/flags.rs"
cargo run --manifest-path "$probe/Cargo.toml" --bin flags 2>&1 | tee results/setup.txt
tail -1 results/setup.txt > results/flags.txt
cargo clippy --manifest-path "$probe/Cargo.toml" --lib -- -D warnings 2>&1 | tee results/example.txt
rustup target add aarch64-apple-darwin
python3 -m pip install -q --break-system-packages ziglang cargo-zigbuild
(cd "$probe" && cargo zigbuild --target aarch64-apple-darwin --lib) 2>&1 | tee results/arm64.txt
cp "$probe/target/aarch64-apple-darwin/debug/liblight_history.dylib" results/
sha256sum results/*.dylib | tee results/checksum.txt
