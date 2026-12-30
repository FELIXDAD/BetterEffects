"""cut4k.py <movies> <out>: the pictures of sync.mp4 at 3840 x 2160, cut without encoding: H.264 and HEVC, two B frames, a keyframe every 50, from picture 25 on (all of them still in the file)"""
import os, struct, subprocess, sys
ff = os.environ.get("FFMPEG") or __import__("imageio_ffmpeg").get_ffmpeg_exe(); d, out = sys.argv[1:3]; os.makedirs(out, exist_ok=True); flags = {"creationflags": 0x08000000} if os.name == "nt" else {}
for name, codec in (("cut25-4k-h264", ["-c:v", "libx264", "-preset", "ultrafast", "-bf", "2", "-g", "50", "-x264-params", "b-adapt=0:scenecut=0"]), ("cut25-4k-hevc", ["-c:v", "libx265", "-preset", "ultrafast", "-tag:v", "hvc1", "-x265-params", "log-level=none:keyint=50:min-keyint=50:scenecut=0:bframes=2:b-adapt=0"])):
    f = "%s/whole.mp4" % out; subprocess.run([ff, "-v", "error", "-y", "-i", d + "/sync.mp4", "-an", "-vf", "scale=3840:2160:flags=neighbor", "-pix_fmt", "yuv420p", *codec, f], check=True, **flags)
    subprocess.run([ff, "-v", "error", "-y", "-ss", "1", "-i", f, "-c", "copy", "%s/%s.mp4" % (out, name)], check=True, **flags); os.remove(f); print(name, os.path.getsize("%s/%s.mp4" % (out, name)))
