#!/bin/bash
set -euo pipefail
test "$GITHUB_ACTIONS" = true
test "$(uname -m)" = arm64
mkdir -p previous target/release out
export PAGE_OLD_APP="$RUNNER_TEMP/previous/BAE.app"
export PAGE_NEW_APP="$RUNNER_TEMP/signed-page/BAE.app"
# Download only the already verified training artifact and verify its pinned checksum again.
if GH_TOKEN="${DOWNLOAD_TOKEN:-}" gh run download 52823775515 -R FELIXDAD/BetterEffects -n bae-aarch64-apple-darwin -D previous 2>/dev/null; then
  unset DOWNLOAD_TOKEN
  image=previous/target/dist/BAE-0.2.13-aarch64-macos.dmg
  echo "f1720ad7cedd9dcd6eef706a51d0590a9beab40777184e876cc1d30790e5888d  $image" | shasum -a 256 -c -
  at=$(mktemp -d)
  hdiutil attach -quiet -readonly -nobrowse -noautoopen -mountpoint "$at" "$image"
  ditto "$at/BAE.app" "$PAGE_OLD_APP"
  hdiutil detach -quiet "$at"
  cp "$PAGE_OLD_APP/Contents/MacOS/"* target/release/
else
  unset DOWNLOAD_TOKEN
  echo 'Prior artifact unavailable. Prepare a 4096-byte control in this CI checkout.'
  cargo build --locked --release -p bae -p bae-aex-runner --bins
  python3 -c 'from pathlib import Path
p=Path("xtask/src/dist.rs")
s=p.read_text()
assert s.count(", \"--pagesize\", \"16384\"")==1
p.write_text(s.replace(", \"--pagesize\", \"16384\"", ", \"--pagesize\", \"4096\""))'
  cargo xtask dist --no-build
  ditto target/dist/*-macos/BAE.app "$PAGE_OLD_APP"
  git restore --source=HEAD --worktree -- xtask/src/dist.rs
fi
codesign --verify --strict --deep --verbose=2 "$PAGE_OLD_APP"
codesign -d --verbose=5 "$PAGE_OLD_APP" 2>&1 | tee out/previous.log
grep -Fx 'Page size=4096' out/previous.log
stat -f 'Old bundle app %z bytes' "$PAGE_OLD_APP/Contents/MacOS/bae"
cargo clippy --locked -p xtask --all-targets --no-deps -- -D warnings
cargo test --locked -p xtask -- macos_bundle_layout
cargo xtask size --no-build --json out/sizes.json --no-breakdown
cargo xtask dist --no-build
python3 -u tools/train-page/open.py target/dist
python3 -c 'import json,os
from pathlib import Path
a=Path(os.environ["PAGE_OLD_APP"])/"Contents/MacOS/bae"
b=Path(os.environ["PAGE_NEW_APP"])/"Contents/MacOS/bae"
size=json.loads(Path("out/sizes.json").read_text())
print("xtask",size["bytes"],"actual",b.stat().st_size,"saved",a.stat().st_size-b.stat().st_size)
assert size["pass"] and b.stat().st_size < a.stat().st_size and abs(b.stat().st_size-size["bytes"])<=4096'
python3 tools/train-page/fixtures.py
cargo test --locked -p xtask -- signed_bundles_rebuild_byte_for_byte --nocapture
cargo test --locked -p bae-update --test updating -- mac::a_bundle_is_exchanged_as_a_whole mac::bundle_delta_changes_signature_page_size --test-threads=1 --nocapture
