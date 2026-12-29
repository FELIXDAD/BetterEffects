# next-win.sh: on GitHub's Windows (no card): #3097, then with item 7 in one tree; the package and the tests as programs
export BAE_REQUIRE_GPU=1; mkdir -p "$ART"
get() { git fetch -q --depth 1 origin $1; git checkout -q FETCH_HEAD -- .; git log --oneline -1 FETCH_HEAD; }
t() { echo "-- $* ($((SECONDS/60)) min)"; cargo test "$@" 2>&1 | grep "^test .*FAILED\|test result\|panicked\|^error\|picture" -A4 | cut -c1-400 | tail -50; }
exe() { T=$(cargo test $1 --no-run --message-format=json 2>/dev/null | python -c "import sys,json; print([m['executable'] for m in map(json.loads, sys.stdin) if m.get('executable')][-1])"); cp "$(cygpath -u "$T")" "$ART/$2"; }
get tmp/src-roto97; echo "== #3097"; cargo test -p bae-effects --test matte -- --nocapture 2>&1 | grep "^test \|test result\|panicked\|^error\|a stroke\|stripe" -A3 | cut -c1-300 | tail -60; exe "-p bae-effects --test matte" matte97.exe
t -p bae-effects --lib roto; t -p bae-vision; t -p bae-motion roto; t -p bae-ui-motion --lib layer_panel; t -p bae-ui-motion --lib effects::
echo "== clippy #3097"; cargo clippy -p bae-effects -p bae-vision -p bae-motion -p bae-ui-motion --all-targets -- -D warnings 2>&1 | grep "^error\|^warning\|Finished" -A8 | tail -60
echo "== the six scenes on the software card ($((SECONDS/60)) min)"; pip install --quiet wgpu==0.24.0 numpy pillow comtypes 2>&1 | tail -1; (cd tmp_ci/loops; ROTO_SRC=$GITHUB_WORKSPACE/crates/bae-effects/src/ ROTO_SOFTWARE=1 PYTHONUTF8=1 python -u scenes.py 2>&1 | grep "overlap\|adapter\|Error" | cut -c1-260)
get tmp/src-rotonext; echo "== with item 7 ($((SECONDS/60)) min)"; cargo test -p bae-shell --lib --no-run 2>&1 | grep -A12 "^error\|Finished" | head -80
t -p bae-shell --lib; t -p bae-gpu --lib viewport; t -p bae-ui-motion --lib disk_frames; t -p bae-ui --lib textures
echo "== clippy ($((SECONDS/60)) min)"; cargo clippy --keep-going -p bae-gpu -p bae-ui -p bae-ui-market -p bae-ui-motion -p bae-plugin -p bae-aex -p bae-shell --all-targets -- -D warnings > c.txt 2>&1; grep "^error" -A16 c.txt | head -200; tail -2 c.txt
echo "== package ($((SECONDS/60)) min)"; cargo xtask dist 2>&1 | grep -A9 "^error\|zip\|Finished" | tail -12; cp target/dist/*windows*.zip "$ART/"; ls -la "$ART"; 7z x -y -opkg target/dist/*windows*.zip >/dev/null; B=$(find pkg -iname bae.exe | head -1)
echo "== the brush, in the package ($((SECONDS/60)) min)"; for a in "roto.py test" "person.py x"; do echo "-- $a"; python -u tmp_ci/${a% *} "$B" "$(cygpath -w "$RUNNER_TEMP")/${a#* }" ${a#* } 2>&1 | grep -v "nothing changes" | cut -c1-260 | head -40; done
echo "== card_gone (no card here)"; python -u tools/windows/card_gone.py "$B" "$(cygpath -w "$RUNNER_TEMP")/cg" untitled saved team aep no_card comes_back 2>&1 | cut -c1-420
for l in "$RUNNER_TEMP"/cg/*/start*/bae.txt; do echo "-- $l"; grep -a "WARN\|ERROR\|lost" "$l" | cut -c1-240 | tail -6; done; echo "== end ($((SECONDS/60)) min)"
