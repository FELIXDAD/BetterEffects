# roto-mac.sh: on GitHub's Mac, in the order of what is needed first: #3058, #3090, the finished program of #3058, #3097, then #3097 with item 7 in one tree
export BAE_REQUIRE_GPU=1; mkdir -p "$ART"
get() { git fetch -q --depth 1 origin $1; git checkout -q FETCH_HEAD -- .; git log --oneline -1 FETCH_HEAD; }
t() { cargo test "$@" 2>&1 | grep "^test .*FAILED\|test result\|panicked\|^error\|corrected\|a stroke\|stripe" -A3 | cut -c1-300 | tail -40; }
run() { echo "== $1 ($((SECONDS/60)) min)"; cargo test -p bae-effects --test matte -- --nocapture 2>&1 | grep "^test \|test result\|panicked\|^error\|a stroke\|stripe" -A3 | cut -c1-300 | tail -60; t -p bae-effects --lib roto; echo "== clippy $1"; cargo clippy -p bae-effects --all-targets -- -D warnings 2>&1 | grep "^error\|^warning\|Finished" -A8 | tail -40; }
prog() { echo "== the program, $1 ($((SECONDS/60)) min)"; cargo build -p bae 2>&1 | grep -A9 "^error\|Finished" | tail -12; strip -x -o bae-roto$1 target/debug/bae && tar czf "$ART/bae-roto$1.tgz" bae-roto$1; }
get tmp/src-roto58; run "#3058"; get tmp/src-roto90; run "#3090"; get tmp/src-roto58; prog 58
[ $SECONDS -lt 5400 ] && { get tmp/src-roto97; run "#3097"; t -p bae-vision; t -p bae-motion roto; t -p bae-ui-motion --lib layer_panel; t -p bae-ui-motion --lib effects::; }
[ $SECONDS -lt 6000 ] && { get tmp/src-rotonext; prog next; }
[ $SECONDS -lt 6600 ] && { echo "== item 7, the smoke run that loses the card ($((SECONDS/60)) min)"; BAE_SMOKE_LOSE_GPU=20 BAE_HOME=$RUNNER_TEMP/h perl -e 'alarm 300; exec @ARGV' target/debug/bae --smoke-test 60 2>&1 | tail -30 | cut -c1-300; }
[ $SECONDS -lt 6900 ] && { echo "== the window's tests ($((SECONDS/60)) min)"; t -p bae-shell --lib; t -p bae-ui-motion --lib disk_frames; }
echo "== end ($((SECONDS/60)) min)"; ls -la "$ART"
