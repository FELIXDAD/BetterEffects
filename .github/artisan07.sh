#!/bin/bash
set -euo pipefail
export XDG_RUNTIME_DIR="$RUNNER_TEMP/desktop"
mkdir -p "$XDG_RUNTIME_DIR" results
chmod 700 "$XDG_RUNTIME_DIR"
export BAE_AEX_RUNNER="$PWD/target/debug/bae-aex-runner" BAE_GPU_BACKEND=vulkan
sudo apt-get update -q
sudo apt-get install -yq libasound2-dev libudev-dev pkg-config libwayland-dev libxkbcommon-dev libfontconfig1-dev libfreetype-dev fonts-liberation mesa-vulkan-drivers
export LC_ALL=C
failed=0
measure() {
    local tag=$1 bin=$2 path=target/release/$2 prefix=results/$1-$2
    if ! cargo rustc --release --locked -p "$bin" --bin "$bin" -- -C strip=none 2>&1 |tee "$prefix.build"; then
        failed=1
        return
    fi
    nm --defined-only -S --size-sort --radix=d "$path" |c++filt -s rust |gzip -1 > "$prefix.nm.gz"
    size -A -d "$path" > "$prefix.sections"
    strip -s -o "$RUNNER_TEMP/stripped" "$path"
    wc -c <"$RUNNER_TEMP/stripped" |tee "$prefix.bytes"
    readelf -SW "$RUNNER_TEMP/stripped" > "$prefix.elf"
}
for tag in slim base current; do
    git restore --worktree -- crates apps/bae Cargo.toml
    case "$tag" in
      base) git restore --source=4c49d7946a6 --worktree -- crates ;;
      current) git restore --source=8d4ce8a96af --worktree -- crates ;;
    esac
    bash .github/linux.sh
    if test "$tag" = slim; then
        measure "$tag" bae-aex-runner
    fi
    measure "$tag" bae
done
git restore --worktree -- crates apps/bae Cargo.toml
cargo fmt -p bae-aex-host -p bae-aex-runner -- --check || failed=1
bash .github/linux.sh
cargo test --locked -p bae-aex-host --lib scene_packet_preserves_bits_and_rejects_partial_messages 2>&1 |tee results/packet-test.txt || failed=1
if cargo build --locked -p bae-aex-runner --example artisan --bin bae-aex-runner; then
    cargo test --locked -p bae-aex-runner --test artisan -- renderer_writes_the_shared_destination discovery_reports_both_renderers --test-threads=1 2>&1 |tee results/draw-test.txt || failed=1
else
    failed=1
fi
cargo clippy --locked -p bae-aex-host -p bae-aex-runner --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" || failed=1
python3 .github/lines.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.txt || failed=1
exit "$failed"
