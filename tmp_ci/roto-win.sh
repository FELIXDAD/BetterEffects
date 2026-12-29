# roto-win.sh: on GitHub's Windows (no card): #3058, then #3090 on top of it; the tests as programs for a computer with a card
export BAE_REQUIRE_GPU=1; mkdir -p "$ART"
run() { echo "== $1"; cargo test -p bae-effects --test matte -- --nocapture 2>&1 | grep "^test \|test result\|panicked\|^error\|corrected\|a stroke\|stripe" -A3 | cut -c1-300 | tail -60; cargo test -p bae-effects --lib roto 2>&1 | grep "test result\|FAILED\|panicked\|^error" -A6
T=$(cargo test -p bae-effects --test matte --no-run --message-format=json 2>/dev/null | python -c "import sys,json; print([m['executable'] for m in map(json.loads, sys.stdin) if m.get('executable')][-1])"); cp "$(cygpath -u "$T")" "$ART/$2"; }
get() { git fetch -q --depth 1 origin $1; git checkout -q FETCH_HEAD -- .; git log --oneline -1 FETCH_HEAD; }
get tmp/src-roto58; run "#3058" matte58.exe
echo "== clippy #3058"; cargo clippy -p bae-effects --all-targets -- -D warnings 2>&1 | grep "^error\|^warning\|Finished" -A8 | tail -40
get tmp/src-roto90; run "#3090" matte90.exe
echo "== clippy #3090"; cargo clippy -p bae-effects --all-targets -- -D warnings 2>&1 | grep "^error\|^warning\|Finished" -A8 | tail -40; ls -la "$ART"
