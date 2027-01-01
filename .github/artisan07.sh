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
for tag in base current; do
    git restore --worktree -- crates Cargo.toml
    if test "$tag" = base; then
        git restore --source=4c49d7946a6 --worktree -- crates
    fi
    bash .github/linux.sh
    sed -i '/^winit = /s/"rwh_06"/"rwh_06", "x11"/' Cargo.toml
    measure "$tag" bae-aex-runner
    measure "$tag" bae
done
exit "$failed"
