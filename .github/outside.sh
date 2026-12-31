#!/bin/bash
# Independent checks on our synthetic inputs only, after the SDK archive is closed.
set -euo pipefail
source .github/functions.sh
out=results/outside
mkdir -p "$out"
runner=crates/bae-aex-runner/src
host=crates/bae-aex-host/src/binary.rs
platform=crates/bae-platform/src/code_page.rs
python .github/insert-outside.py sprites
run sprites cargo test --locked -p bae-aex-runner --lib sprite_ -- --test-threads=1 --nocapture
grep 'sprite_source_retries_with_the_hidden_precomp_metadata' "$out/sprites.txt"
grep 'sprite_pixels_are_the_source_square_at_full_size' "$out/sprites.txt"
git restore "$runner/host.rs" "$runner/aegp/layers.rs"
python .github/insert-outside.py old
test_case old-locale bae-aex-host lib chinese_categories_on_utf8_windows
git restore "$host"
git apply .github/local-names.patch
cp "$host" measured/new-names.rs
cp "$platform" measured/new-locale.rs
python .github/insert-outside.py new
test_case locale bae-aex-host lib chinese_categories_on_utf8_windows
cp measured/new-names.rs "$host"
cp measured/new-locale.rs "$platform"
test_case legacy bae-platform lib legacy_names_follow_the_system_locale_only_with_a_utf8_acp
test_case ansi bae-aex-host lib names_are_in_the_systems_letters
run clippy cargo clippy --locked -p bae-aex-host -p bae-platform --all-targets --no-deps -- -D warnings
git apply -R .github/local-names.patch
git diff --exit-code HEAD -- apps crates
echo "passed" > "$out/status.txt"
