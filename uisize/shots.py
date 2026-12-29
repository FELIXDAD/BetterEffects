"""shots.py <before exe> <after exe> <out dir>: pictures of the window at several sizes by both programs, and
whether they are the same, pixel by pixel. No window is opened (bae --headless --smoke-test)."""
import os, struct, subprocess, sys, zlib
from pathlib import Path

SELECT = 'smoke.select{"layers":["/comps/Main/layers/Star"]}'
# name, size, scale, language, actions, whether both have to be the same
SCENES = [
    ("wide-zh", "1920x1080", "1", "zh-CN", SELECT, True),
    ("wide-en", "2560x1440", "1", "en", SELECT, True),
    ("wide-zh-150", "1920x1080", "1.5", "zh-CN", SELECT, True),
    ("plain-1440", "1440x900", "1", "zh-CN", 'smoke.select{"layers":[]}', True),
    ("shape-1512", "1512x945", "2", "zh-CN", SELECT, False),
    ("shape-1280", "1280x720", "1", "zh-CN", SELECT, False),
    ("shape-1024", "1024x640", "1", "zh-CN", SELECT, False),
    ("shape-853", "853x480", "1.5", "zh-CN", SELECT, False),
    ("shape-853-en", "853x480", "1.5", "en", SELECT, False),
]

def read_bmp(path):
    b = Path(path).read_bytes()
    off, = struct.unpack_from("<I", b, 10); w, h = struct.unpack_from("<ii", b, 18)
    return w, abs(h), b[off:]

def write_png(path, w, h, bgra):
    rows = bytearray()
    for y in range(h):
        row = bgra[y * w * 4:(y + 1) * w * 4]
        rgb = bytearray(w * 3); rgb[0::3] = row[2::4]; rgb[1::3] = row[1::4]; rgb[2::3] = row[0::4]
        rows += b"\0" + rgb
    chunk = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
    Path(path).write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
                           + chunk(b"IDAT", zlib.compress(bytes(rows), 6)) + chunk(b"IEND", b""))

def shot(exe, out, size, scale, lang, invoke, pointer="", more=None):
    env = dict(os.environ, BAE_LANG=lang, BAE_SMOKE_DEMO="1", BAE_SMOKE_INVOKE=invoke, BAE_SMOKE_SIZE=size,
               BAE_SMOKE_SCALE=scale, BAE_SMOKE_SCREENSHOT=str(out), BAE_SMOKE_POINTER=pointer, BAE_LOG="error", **(more or {}))
    r = subprocess.run([exe, "--headless", "--smoke-test", "30"], env=env, capture_output=True, text=True, timeout=300)
    if r.returncode or not Path(out).exists():
        print("  failed:", (r.stdout + r.stderr)[-400:]); return None
    return read_bmp(out)

def main(before, after, out):
    out = Path(out); out.mkdir(parents=True, exist_ok=True); bad = 0
    for name, size, scale, lang, invoke, same in SCENES:
        if os.environ.get('ONLY_SAME') and not same: continue
        a = shot(before, out / "a.bmp", size, scale, lang, invoke)
        b = shot(after, out / "b.bmp", size, scale, lang, invoke)
        if a is None or b is None: bad += 1; continue
        # The composition's picture may not be ready in one of them: tried again, both.
        for _ in range(4):
            if a[2] == b[2]: break
            a = shot(before, out / "a.bmp", size, scale, lang, invoke) or a
            if a[2] == b[2]: break
            b = shot(after, out / "b.bmp", size, scale, lang, invoke) or b
        differ = sum(1 for i in range(0, len(a[2]), 4) if a[2][i:i + 3] != b[2][i:i + 3]) if a[2] != b[2] else 0
        most = max((abs(x - y) for x, y in zip(a[2], b[2]) if x != y), default=0) if differ else 0
        if same and differ:
            # Does the program before differ from itself as much?
            c = shot(before, out / "a.bmp", size, scale, lang, invoke) or a
            own = sum(1 for i in range(0, len(a[2]), 4) if a[2][i:i + 3] != c[2][i:i + 3]) if a[2] != c[2] else 0
            print(f"  {name}: by {most} of 255 at most; two runs of the one before differ in {own}", flush=True)
        ok = not (same and differ and (most > 1 or differ > 50)); bad += not ok
        print(f"{name}: {differ} of {a[0] * a[1]} pixels differ" + ("" if ok else "   <- have to be the same"), flush=True)
        write_png(out / f"{name}-after.png", *b)
        if differ: write_png(out / f"{name}-before.png", *a)
    for f in ("a.bmp", "b.bmp"): (out / f).unlink(missing_ok=True)
    sys.exit(bad > 0)

if __name__ == "__main__":
    main(*sys.argv[1:4])
