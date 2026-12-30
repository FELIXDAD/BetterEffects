"""trims.py <sources> <trimmed>: what FFmpeg finds in movies cut without encoding (`<source>-<first>-<count>.mp4`, by cost.rs): is each frame its picture, and does each click (one with every tenth picture; not that of the first frame, whose sound begins inside a packet) come as long after it as in the source?"""
import os, struct, subprocess, sys
FF = os.environ.get("FFMPEG") or __import__("imageio_ffmpeg").get_ffmpeg_exe(); src, out = sys.argv[1:3]; bad = 0
def run(*a): return subprocess.run([FF, "-v", "error", *a], capture_output=True).stdout
def read(path):
    head = subprocess.run([FF, "-i", path], capture_output=True, text=True).stderr; w, h = map(int, __import__("re").search(r"Video:.*?, (\d+)x(\d+)", head).groups())
    g = run("-i", path, "-map", "0:v", "-f", "rawvideo", "-pix_fmt", "gray", "-"); n = w * h; shown = [sum((g[k * n + h // 4 * w + (2 * i + 1) * w // 16] > 128) << 7 - i for i in range(8)) for k in range(len(g) // n)]
    s = run("-i", path, "-map", "0:a", "-af", "aresample=first_pts=0", "-ac", "1", "-ar", "48000", "-f", "s16le", "-"); s = struct.unpack("<%dh" % (len(s) // 2), s); clicks, i = [], 0
    while i < len(s):
        if abs(s[i]) > 9000: clicks.append(i); i += 6000
        i += 1
    at = {v: k * 1920 for k, v in enumerate(shown)}; off = []
    for c in clicks:
        v = min((v for v in at if v % 10 == 0), key=lambda v: abs(at[v] - c), default=None)
        if v is not None and at[v] and abs(at[v] - c) < 9000: off.append(round((c - at[v]) / 48, 1))
    return shown, off
for name in sorted(os.listdir(out)):
    if not name.endswith(".mp4"): continue
    of, first, count = name[:-4].rsplit("-", 2); a, b = read(src + "/" + of + ".mp4"), read(out + "/" + name); first, count = int(first) + a[0][0], int(count); frames = b[0] == list(range(first, first + count)); near = b[1] and all(abs(x - a[1][0]) < 1.5 for x in b[1]); bad += not (frames and near)
    print("%-28s %s: from picture %s on, %d frames%s | clicks after their pictures (ms) %s, in the source %s" % (name, "RIGHT" if frames and near else "WRONG", b[0][:1], len(b[0]), "" if frames else " " + str(b[0]), b[1], a[1][:3]))
sys.exit(bad)
