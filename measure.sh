set -euo pipefail
mkdir -p results
python3 -m pip install --break-system-packages --quiet imageio-ffmpeg==0.6.0 psutil
python3 movie.py generate > results/streams.txt
for name in base fixed; do
if [[ $name == base ]]; then
  git show 3b1a71efdd4:crates/bae-media/src/cache.rs > crates/bae-media/src/cache.rs
  git show 3b1a71efdd4:crates/bae-media/src/library.rs > crates/bae-media/src/library.rs
else
  git checkout HEAD -- crates/bae-media/src/library.rs crates/bae-media/src/cache.rs
fi
git checkout HEAD -- crates/bae-media/src/apple/direct.rs crates/bae-media/src/apple/mod.rs
python3 - <<'PY'
from pathlib import Path
p=Path('crates/bae-media/src/apple/mod.rs')
s=p.read_text()
a="let buffer = self.pixel_buffer(request.index)?;"
s=s.replace(a,'let buffer = timing::time(Stage::Decode, || self.pixel_buffer(request.index))?;')
p.write_text(s)
from pathlib import Path
p=Path('crates/bae-media/src/apple/direct.rs')
s=p.read_text()
anchor='let status = unsafe { self.session.decode_frame(&sample, flags, refcon, &mut info) };'
assert anchor in s
p.write_text(s.replace(anchor,'if !output { crate::timing::note(crate::timing::Event::Passed); } '+anchor))
p=Path('crates/bae-media/src/library.rs')
s=p.read_text()
a='session.decoded.store(NOT_ASKED, Ordering::Relaxed);'
i=s.index(a,s.index('fn decode_locked('))
p.write_text(s[:i]+'eprintln!("TARGET {} {:?}",request.index, std::thread::current().id());'+s[i:])
PY
python3 movie.py "$name"
done
python3 movie.py verify | tee results/comparison.txt
