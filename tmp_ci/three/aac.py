"""aac.py <folder>: the same by FFmpeg: how much of each tone (440 Hz left, 1000 Hz right) is in each channel, and how far the first 2048 samples are off"""
import os, subprocess, sys, numpy as np
ff = os.environ.get("FFMPEG") or __import__("imageio_ffmpeg").get_ffmpeg_exe(); d = sys.argv[1]; t = lambda hz, n: 0.4 * np.sin(2 * np.pi * hz * np.arange(n) / 48000)
for f in sorted(os.listdir(d)):
    if not f.endswith(".mp4"): continue
    p = np.frombuffer(subprocess.run([ff, "-v", "error", "-i", d + "/" + f, "-map", "0:a", "-f", "f32le", "-ar", "48000", "-"], capture_output=True).stdout, np.float32).reshape(-1, 2); n = len(p); L = t(440, n); R = -L if f.startswith("anti") else t(1000, n); w = slice(4800, 52800); of = lambda x, y: float((x[w] * y[w]).sum() / (y[w] ** 2).sum())
    print("%-24s left %+.2f of the left, %+.2f of the right; right %+.2f, %+.2f; first 2048 off by %.3f; %d samples" % (f, of(p[:, 0], L), of(p[:, 0], R), of(p[:, 1], L), of(p[:, 1], R), np.abs(p[:2048, 0] - L[:2048]).max(), n))
