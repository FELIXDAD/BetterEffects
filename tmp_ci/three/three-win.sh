# three-win.sh <tests|all>: on GitHub's Windows (no card, no HEVC decoder): #3141, #3146 and #3147 in one tree: tests, sound, trims by FFmpeg, speed of cut movies; the same without them; all: the package and three programs on the movies, too
mkdir -p "$ART"; export PYTHONUTF8=1; E=tmp_ci/edits; T=tmp_ci/three
t() { echo "-- $* ($((SECONDS/60)) min)"; cargo test --no-fail-fast "$@" 2>&1 | grep "^test .*FAILED\|test result\|panicked\|^error\|are wrong\|wrong\|SKIP\|cost|\|aac|\|speed|\|off by" -A2 | cut -c1-420 | tail -${N:-90}; }
python -c "import platform; print(platform.platform())"; pip install --quiet pillow numpy imageio-ffmpeg 2>&1 | tail -1
python -u $E/large.py $E/movies >/dev/null; mkdir -p cuts speed; python -u $E/cut4k.py $E/movies cuts; rm -f cuts/*hevc*; cp cuts/cut25-4k-h264.mp4 $E/movies/qt-cut25-b2.mp4 $E/movies/sync.mp4 speed/; cp $E/movies/{cut10-b0,cut10-b2,cut10-b2-sound,qt-cut25-b0,qt-cut25-b2,h264-25-b2}.mp4 $E/jumps/gop10-cut25-*.mp4 cuts/
sound() { rm -rf aac; mkdir aac; cp $T/zz_aac.rs $T/zz_speed.rs crates/bae-media/tests/; AAC_OUT=$(cygpath -w "$PWD/aac") SPEED_DIR=$(cygpath -w "$PWD/speed") N=60 t -p bae-media --test zz_aac -- --nocapture; SPEED_DIR=$(cygpath -w "$PWD/speed") t --release -p bae-media --test zz_speed -- --nocapture; python -u $T/aac.py aac; rm crates/bae-media/tests/zz_*.rs; }
echo "== with the three"; t -p bae-media --test edited_movies --test uneven_movies --test movie_audio --test trim_sound -- --nocapture; t -p bae-media --lib; sound
cp crates/bae-media/src/media_foundation/tests.rs keep.rs; mkdir -p pieces/copy pieces/again; cat $E/cost.rs >> crates/bae-media/src/media_foundation/tests.rs; TRIMS_FROM=$(cygpath -w "$PWD/$E/trims") TRIMS_TO=$(cygpath -w "$PWD/pieces") t -p bae-media --lib zz_pieces -- --nocapture; mv keep.rs crates/bae-media/src/media_foundation/tests.rs
for d in copy again; do echo "== the pieces, by FFmpeg: $d"; python -u $E/trims.py $E/trims pieces/$d; done
echo "== clippy ($((SECONDS/60)) min)"; cargo clippy -p bae-media --all-targets -- -D warnings 2>&1 | grep "^error\|^warning\|Finished" -A8 | tail -40
echo "== without them (next/0.2.11)"; cp -r crates/bae-media/src fixed; git fetch -q --depth 1 origin next/0.2.11; rm crates/bae-media/src/media_foundation/masked.rs; git checkout -q FETCH_HEAD -- crates/bae-media/src; t -p bae-media --test uneven_movies --test movie_audio -- --nocapture; sound; cp -r fixed/. crates/bae-media/src/
[ "$1" = all ] || { echo "== end ($((SECONDS/60)) min)"; exit 0; }
echo "== the program ($((SECONDS/60)) min)"; cargo xtask dist 2>&1 | grep -A9 "^error\|windows.zip" | tail -12; cp target/dist/*windows*.zip "$ART/"; mkdir p0 p1 p2; 7z x -y -op2 "$(ls target/dist/*windows.zip | head -1)" >/dev/null
gh release download v0.2.9 -R "$GITHUB_REPOSITORY" -p "BAE-0.2.9-x86_64-windows.zip" -D a; gh release download v0.2.11 -R "$GITHUB_REPOSITORY" -p "BAE-0.2.11-x86_64-windows.zip" -D b || gh run download 52659215128 -R "$GITHUB_REPOSITORY" -n bae-x86_64-pc-windows-msvc-91bb99f43f-1 -D b
7z x -y -op0 "$(find a -name '*.zip')" >/dev/null; 7z x -y -op1 "$(find b -name '*windows.zip' | head -1)" >/dev/null; exe() { find p$1 -iname bae.exe | head -1; }
echo "== the new one, all movies"; python -u $E/bae.py "$(exe 2)" $E/movies o; python -u $E/bae.py "$(exe 2)" $E/jumps oj
for k in 1 2 3; do for x in 0 1 2; do echo "== cut ones, $k: $("$(exe $x)" --version) (p$x)"; FRAMES=0,20,1,19,0,2,18,0,5,20,0,1 python -u $E/bae.py "$(exe $x)" cuts o-$x-$k 2>&1 | grep RIGHT | cut -c1-190; done; done
echo "== end ($((SECONDS/60)) min)"
