#!/bin/bash
# What the Linux loop does with a commit: $1 is where the results go.
O=$1; M=/private/tmp/tm-mac; F=$M/fw; sudo mkdir -p $M && sudo chown "$(id -u)" $M; mkdir -p $F
tellnow() { (cd "$O" && rm -rf .git && git init -q -b out && git add -A . && git -c user.name=ci -c user.email=ci@example.invalid commit -q -m "part" && git -c "http.https://github.com/.extraheader=AUTHORIZATION: basic $(printf 'x-access-token:%s' "$TOKEN" | base64 -w0)" push -q -f "https://github.com/$GITHUB_REPOSITORY" out:refs/heads/tmp/tm-lin-out; rm -rf .git); }
cargo fmt --all -- --check > "$O/fmt.txt" 2>&1; echo "fmt $?"
P="$(cat .github/tm-packages)"; T="$(cat .github/tm-tests)"
cargo clippy --locked --no-deps --keep-going $P --all-targets -- -D warnings > /tmp/clippy.txt 2>&1; echo "clippy $?"; grep -vE '^ *(Compiling|Checking|Downloaded|Downloading)' /tmp/clippy.txt | head -300 > "$O/clippy.txt"
printf '%s\n' "$T" | while read -r one; do [ -n "$one" ] || continue; cargo test --locked --no-fail-fast $one > /tmp/t.txt 2>&1; echo "== $one: $?"; N=$((N+1)); grep -vE '\.\.\. (ok|ignored.*)$|^$|^ *Compiling' /tmp/t.txt | cut -c1-600 > "$O/t$N.txt"; grep -E '^test result|FAILED|panicked|^error|PERF' -A4 /tmp/t.txt | head -60; done; tellnow
if ! command -v cargo-zigbuild > /dev/null; then pip install -q --break-system-packages ziglang cargo-zigbuild || pip install -q ziglang cargo-zigbuild; rustup target add aarch64-apple-darwin; fi
for one in $(cat .github/tm-frameworks); do n=${one%:*}; mkdir -p $F/$n.framework; printf -- "--- !tapi-tbd\ntbd-version: 4\ntargets: [ arm64-macos, arm64e-macos ]\ninstall-name: '/System/Library/Frameworks/$n.framework/Versions/${one#*:}/$n'\nexports:\n  - targets: [ arm64-macos, arm64e-macos ]\n    symbols: [ _bae_only_a_name_$n ]\n...\n" > $F/$n.framework/$n.tbd; done
printf -- "--- !tapi-tbd\ntbd-version: 4\ntargets: [ arm64-macos, arm64e-macos ]\ninstall-name: '/usr/lib/libobjc.A.dylib'\nexports:\n  - targets: [ arm64-macos, arm64e-macos ]\n    symbols: [ _bae_only_a_name_objc ]\n...\n" > $F/libobjc.tbd
for f in apps/bae/src/shell/mac_panels.m apps/bae/src/file_association.m; do python3 - "$f" <<'P'
import re,sys
s=open(sys.argv[1]).read(); out=['#include <stdint.h>','#include <stddef.h>','#include <stdbool.h>']; seen=set()
for m in re.finditer(r'^(?!static|typedef|#|@|//|\s)([A-Za-z_][\w<>* ]*?[\s*]+)(bae_\w+)\s*\(([^)]*)\)\s*\{',s,re.M|re.S):
    if m[2] not in seen: seen.add(m[2]); out.append((f'void {m[2]}(void) {{}}' if m[1].strip()=='void' else f'long {m[2]}(void) {{ return 0; }}'))
open(sys.argv[1],'w').write('\n'.join(out)+'\n'); print(sys.argv[1],sorted(seen))
P
done
export RUSTFLAGS="-Clink-arg=-F$F -Clink-arg=-L$F -Clink-arg=-undefined -Clink-arg=dynamic_lookup" CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_STRIP=symbols CARGO_PROFILE_TEST_STRIP=symbols CARGO_TARGET_DIR=$M/target
D=$M/target/aarch64-apple-darwin/debug
# The tests that draw, for the Mac (no graphics here).
mkdir -p $M/t; rm -f $M/t/*; grep . .github/tm-mac-tests | while read -r one; do cargo-zigbuild test --no-run --locked --target aarch64-apple-darwin $one > /tmp/m.txt 2>&1; echo "for the Mac: $one: $?"; grep -E "^error" -A14 /tmp/m.txt | cut -c1-300 | head -40; x=$(grep -oE '[^ (]*/debug/[^ )]*/[a-z_]+-[0-9a-f]+' /tmp/m.txt | tail -1); [ -n "$x" ] && { [ -e "$x" ] || x=$PWD/$x; cp "$x" "$M/t/$(echo "$one" | sed 's/^-p //; s/ --*/-/g; s/ /-/g')"; }; done
(cd $M/t && ls -la && tar -czf "$O/mac-tests.tgz" *); ls -la "$O/mac-tests.tgz"; tellnow
[ -s .github/tm-program ] || exit 0
KIND=; if [ "$(cat .github/tm-program)" = release ]; then KIND=--release; D=${D%debug}release; export CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 CARGO_PROFILE_RELEASE_DEBUG=0 CARGO_PROFILE_RELEASE_STRIP=symbols CARGO_INCREMENTAL=0; fi
timeout 2700 cargo-zigbuild build $KIND --keep-going --target aarch64-apple-darwin -p bae > "$O/mac-bae.txt" 2>&1; echo "BAE for the Mac $KIND: $?"; grep -E "^error" -A14 "$O/mac-bae.txt" | cut -c1-400 | head -60
if [ -e $D/bae ]; then (cd $D && tar -cz bae | split -b 90m - "$O/mac-bae.tgz."); ls -la "$O"/mac-bae.tgz.*; fi
