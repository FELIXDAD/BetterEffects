"""large.py <movies>: movies as the reporter of #3109 has them (2400 x 1440, preset fast, crf 14), the pictures of sync.mp4 in them: with the edit list, without it, without B frames"""
import os, subprocess, sys
ff = os.environ.get("FFMPEG") or __import__("imageio_ffmpeg").get_ffmpeg_exe(); d = sys.argv[1]; flags = {"creationflags": 0x08000000} if os.name == "nt" else {}
print(subprocess.run([ff, "-version"], capture_output=True, text=True, **flags).stdout.split("\n")[0][:60])
B = ["-x264-params", "b-adapt=0:scenecut=0"]   # (Pictures as plain as these would get no B frames at all.)
for name, more in (("large", B), ("large-noedit", [*B, "-use_editlist", "0"]), ("large-b0", ["-bf", "0"])): subprocess.run([ff, "-v", "error", "-y", "-i", d + "/sync.mp4", "-an", "-vf", "scale=2400:1440:flags=neighbor", "-c:v", "libx264", "-preset", "fast", "-crf", "14", "-pix_fmt", "yuv420p", *more, "%s/%s.mp4" % (d, name)], check=True, **flags); print(name, os.path.getsize("%s/%s.mp4" % (d, name)))
