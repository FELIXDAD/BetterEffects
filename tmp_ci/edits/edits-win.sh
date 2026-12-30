# edits-win.sh <tests|short|dist>, short: without the cost: on GitHub's Windows: the tests of bae-media with the fix, those of the movies without it, what it costs, then the program with the 25 movies
mkdir -p "$ART"; export PYTHONUTF8=1; case "$(cmd //c ver)" in *20348*) V=22;; *) V=25;; esac
t() { echo "-- $* ($((SECONDS/60)) min)"; cargo test --no-fail-fast "$@" 2>&1 | grep "^test \|test result\|panicked\|^error\|are wrong\|wrong\|new pictures|\|SKIP\|cost|" -A2 | cut -c1-420 | tail -${N:-90}; }
E=tmp_ci/edits
early() { d=$(mktemp -d); cp early.txt $d/out.txt; echo ok > $d/status; echo early > $d/command; (cd $d; git init -q -b out; git config user.name bot; git config user.email bot@users.noreply.github.com; git add -A; git commit -qm out; git push -qf "https://x-access-token:$GH_TOKEN@github.com/$GITHUB_REPOSITORY" "HEAD:refs/heads/tmp/out-oi-$1--1"); }
if [ "$1" != dist ]; then python -c "import platform; print(platform.platform())" > early.txt; for d in $E/movies $E/jumps $E/trims crates/bae-media/tests/fixtures crates/bae-media/tests/fixtures/uneven; do echo "-- $d"; python -u $E/sizes.py $d; done >> early.txt 2>&1; early sizes$V; cut -c1-200 early.txt; fi
python -c "import platform; print(platform.platform())"; pip install --quiet pillow imageio-ffmpeg 2>&1 | tail -1
[ "$1$V" = tests25 ] && { echo "== truth values in shaders (no card, FXC)"; pip install --quiet wgpu==0.24.0 numpy 2>&1 | tail -1; (cd tmp_ci/loops; ROTO_SRC=$GITHUB_WORKSPACE/crates/bae-effects/src/ ROTO_SOFTWARE=1 WGPU_BACKEND_TYPE=D3D12 perl -e 'alarm 180; exec @ARGV' python -u truth.py 2>&1 | cut -c1-300 | tail -70); }
python -u $E/large.py $E/movies; FF=$(python -c "import imageio_ffmpeg; print(imageio_ffmpeg.get_ffmpeg_exe())")
if [ "$1" != dist ]; then
mkdir -p cost net; cp $E/movies/{sync,cut10-b2,qt-cut25-b0,late5-b2-sound,h264-60-b2,large}.mp4 cost/; "$FF" -v error -y -f lavfi -i testsrc2=s=320x180:r=25 -t 3600 -c:v libx264 -preset ultrafast -bf 2 -g 50 -x264-params b-adapt=0 -pix_fmt yuv420p cost/hour.mp4
python - <<'P'
import struct
d = open("cost/hour.mp4", "rb").read(); i = d.rindex(b"moov") - 4; n = 1 << 31   # 2 GB of nothing between the pictures and the header at the end
with open("net/hour-2GB.mp4", "wb") as f: f.write(d[:i]); f.write(struct.pack(">I4sQ", 1, b"free", n)); f.seek(n - 16, 1); f.write(d[i:])
P
cp cost/sync.mp4 net/; powershell -Command "New-SmbShare -Name bae -Path '$(cygpath -w "$PWD/net")' -FullAccess Everyone | Out-Null; Get-ChildItem \\\\localhost\\bae | Format-Table Length,Name"; ls -la cost net | awk '{print $5,$9}'
echo "== with the fix"; git log --oneline -1; cargo check -p bae-media --all-targets 2>&1 | grep "^error" -A14 | head -80; t -p bae-media --test edited_movies --test uneven_movies -- --nocapture;
N=60 t -p bae-media --lib mp4; N=60 t -p bae-media --lib media_foundation
N=30 t -p bae-media --test trim_sound --test movie_audio
cp crates/bae-media/src/media_foundation/tests.rs keep.rs; mkdir -p pieces/copy pieces/again; export TRIMS_FROM=$(cygpath -w "$PWD/$E/trims") TRIMS_TO=$(cygpath -w "$PWD/pieces"); cat $E/cost.rs >> crates/bae-media/src/media_foundation/tests.rs
if [ "$1" = tests ]; then for d in "$(cygpath -w "$PWD/cost")" '\\localhost\bae'; do echo "-- movies in $d"; EDITS_DIR=$d N=60 t --release -p bae-media --lib zz_ -- --nocapture --test-threads=1; done; else N=60 t -p bae-media --lib zz_ -- --nocapture --test-threads=1; fi
for d in copy again; do echo "== the pieces, by FFmpeg: $d"; python -u $E/trims.py $E/trims pieces/$d; done; mv keep.rs crates/bae-media/src/media_foundation/tests.rs
echo "== clippy ($((SECONDS/60)) min)"; cargo clippy -p bae-media --all-targets -- -D warnings 2>&1 | grep "^error\|^warning\|Finished" -A8 | tail -40
echo "== without the fix"; cp -r crates/bae-media/src fixed; git fetch -q --depth 1 origin ${BASE:-fix/movies-whose-edits-windows-leaves}; git checkout -q FETCH_HEAD -- crates/bae-media/src;  N=60 t -p bae-media --test edited_movies --test uneven_movies --test trim_sound -- --nocapture; N=30 t -p bae-media --lib sound_opens; cp -r fixed/. crates/bae-media/src/; ls crates/bae-media/src/media_foundation/edits.rs
fi; [ "$1" != dist ] && { echo "== end ($((SECONDS/60)) min)"; exit 0; }
echo "== the program ($((SECONDS/60)) min)"
cargo xtask dist 2>&1 | grep -A9 "^error\|zip\|Finished" | tail -12; cp target/dist/*windows*.zip "$ART/"; 7z x -y -opkg target/dist/*windows*.zip >/dev/null; B=$(find pkg -iname bae.exe | head -1)
ls -la "$B"; python -u $E/bae.py "$B" $E/movies o; python -u $E/bae.py "$B" $E/jumps o2; mkdir -p cuts; python -u $E/cut4k.py $E/movies cuts; cp $E/movies/{qt-cut25-b0,qt-cut25-b2}.mp4 $E/jumps/gop10-cut25-*.mp4 cuts/; echo "== to and fro"; FRAMES=0,20,1,19,0,2,18,0,5,20,0,1 python -u $E/bae.py "$B" cuts o3; grep -ah "first pictures of" o*/bae.txt | sed "s/.*The first/The first/" | sort | uniq -c; echo "== end ($((SECONDS/60)) min)"
