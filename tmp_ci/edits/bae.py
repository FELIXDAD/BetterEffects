"""bae.py <bae> <movies> <out>: the pictures the finished BAE shows of each movie at frames 0, 1, 2, 20, the last, then 5; and of `sync.mp4` (100 pictures, a click with every tenth) an export, read back with FFmpeg: is every frame its picture, does each click come with it?"""
import json, os, re, struct, subprocess, sys, time; from PIL import Image
bae, movies, out = (os.path.abspath(a) for a in sys.argv[1:4]); os.makedirs(out + "/home", exist_ok=True); FF = os.environ.get("FFMPEG") or __import__("imageio_ffmpeg").get_ffmpeg_exe(); W, H, F = 320, 180, 10; env = {**os.environ, "BAE_HOME": out + "/home"}
flags = {"creationflags": 0x08000000} if os.name == "nt" else {}; js = lambda t: json.dumps(t.replace("\\", "/"))
def number(g, w=W, h=H):
    n = 0
    for i in range(F):
        x = (2 * i + 1) * w // (2 * F); top, low = g[h // 4 * w + x], g[h * 3 // 4 * w + x]
        if abs(top - low) < 100: return None
        n = n * 2 + (top > low)
    return n
class Agent:
    def __init__(s, project):
        s.p = subprocess.Popen([bae, "--safe-mode", "--log", "info", "mcp", project, "--create", "--permission", "any-layer"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=open(out + "/bae.txt", "ab"), env=env, **flags); s.n = 0
        s.ask("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "edits", "version": "1"}}); s.p.stdin.write(b'{"jsonrpc":"2.0","method":"notifications/initialized"}\n')
    def ask(s, m, a):
        s.n += 1; s.p.stdin.write(json.dumps({"jsonrpc": "2.0", "id": s.n, "method": m, "params": a}).encode() + b"\n"); s.p.stdin.flush()
        for l in s.p.stdout:
            d = json.loads(l)
            if d.get("id") == s.n: return d
        raise SystemExit("BAE ended")
    def script(s, t):
        d = s.ask("tools/call", {"name": "script_run", "arguments": {"source": t}}); o = (d.get("result", {}).get("structuredContent") or {}).get("output") or {}; return o.get("result") if not o.get("error") and o else "ERROR " + json.dumps(d)[:300]
    def end(s): s.p.stdin.close(); s.p.wait(60)
project = out + "/edits.bae"; a = Agent(project); FIND = "var c, i; for (i = 1; i <= app.project.numItems; i++) if (app.project.item(i).name == %s && app.project.item(i) instanceof CompItem) c = app.project.item(i); "
for f in sorted(os.listdir(movies)):
    if not f.endswith((".mp4", ".mov")): continue
    name = "c " + f[:-4]; told = a.script("var f = app.project.importFile(new ImportOptions(new File(%s))); var c = app.project.items.addComp(%s, f.width, f.height, 1, f.duration, f.frameRate); c.layers.add(f); [f.duration, f.frameRate, f.hasAudio, f.footageMissing].join(' ')" % (js(movies + "/" + f), json.dumps(name)))
    try: length, rate = (float(v) for v in told.split()[:2]); n = round(length * rate)
    except ValueError: print("%-24s %s" % (f, told[:300])); continue
    got = []
    for k in ([int(v) for v in os.environ["FRAMES"].split(",")] if os.environ.get("FRAMES") else (0, 1, 2, 20, n - 1, 5)):
        q = out + "/f.png"; os.path.exists(q) and os.remove(q); a.script((FIND % json.dumps(name)) + "c.saveFrameToPng(%d / c.frameRate, new File(%s)); 'ok'" % (k, js(q))); end = time.time() + 20; im = None
        while im is None and time.time() < end:
            try: im = Image.open(q).convert("L"); im.load()
            except OSError: im = None; time.sleep(.05)
        got.append((k, number(im.tobytes(), *im.size) if im else "none"))
    want = -10 if f.startswith("cut10") else -25 if "cut25" in f else 0; late = {k - v for k, v in got if isinstance(v, int)}; print("%-24s %s frames at %s | %s | %s" % (f, n, told.split()[1], "  ".join("%d:%s" % g for g in got), "RIGHT" if late == {want} and all(isinstance(v, int) for _, v in got) else "NOT RIGHT: frame less picture %s, should be %d" % (sorted(late), want)), flush=True)
a.script("app.project.save(); 'ok'"); a.end(); log = open(out + "/bae.txt", encoding="utf8", errors="replace").read(); print("decoded by:", sorted(set(re.findall(r"(?:decoder|transform|hardware)[^\n]{0,140}", re.sub(r"\x1b\[[0-9;]*m", "", log))))[:4])
said = sorted(set(re.findall(r"(?:times Windows gives|The first pictures of)[^\n]*", re.sub(r"\x1b\[[0-9;]*m", "", log)))); print("the log says of %d:" % len(said), *said, sep="\n  ")
if os.path.exists(movies + "/sync.mp4"):
    to = out + "/exported.mp4"; r = subprocess.run([bae, "--safe-mode", "render", project, "--comp", "c sync", "--frames", "all", "-o", to, "--json"], capture_output=True, text=True, env=env, timeout=120, **flags); print("export:", r.returncode, (r.stdout + r.stderr)[-200:].replace("\n", " "))
    def boxes(b, *path):
        for want in path:
            i = 0
            while i + 8 <= len(b) and b[i + 4:i + 8] != want: i += max(8, struct.unpack_from(">I", b, i)[0] if struct.unpack_from(">I", b, i)[0] != 1 else struct.unpack_from(">Q", b, i + 8)[0])
            b = b[i + (16 if struct.unpack_from(">I", b, i)[0] == 1 else 8):i + struct.unpack_from(">I", b, i)[0]] if i + 8 <= len(b) else b""
        return b
    for what, f in (("the movie", movies + "/sync.mp4"), ("the export", to)):
        data = open(f, "rb").read(); moov = data[data.rindex(b"moov") + 4:]; i = 0
        while i + 8 <= len(moov):
            n, kind = struct.unpack_from(">I4s", moov, i)
            if kind == b"trak": t = moov[i + 8:i + n]; e = boxes(t, b"edts", b"elst"); c = boxes(t, b"mdia", b"minf", b"stbl", b"ctts"); print("%s, %s: scale %d, edits %s, first ctts %s" % (what, boxes(t, b"mdia", b"hdlr")[8:12].decode(), struct.unpack_from(">I", boxes(t, b"mdia", b"mdhd"), 12)[0], [struct.unpack_from(">Ii", e, 8 + 12 * k) for k in range(struct.unpack_from(">I", e, 4)[0])] if e else "none", [struct.unpack_from(">Ii", c, 8 + 8 * k) for k in range(min(4, struct.unpack_from(">I", c, 4)[0]))] if c else "none"))
            if n < 8 or kind not in (b"mvhd", b"trak", b"iods", b"udta", b"meta", b"free", b"uuid"): break
            i += n
        g = subprocess.run([FF, "-v", "error", "-i", f, "-f", "rawvideo", "-pix_fmt", "gray", "-"], capture_output=True, **flags).stdout; shown = [number(g[i:i + W * H]) for i in range(0, len(g) - W * H + 1, W * H)]
        s = subprocess.run([FF, "-v", "error", "-i", f, "-vn", "-ac", "1", "-ar", "48000", "-f", "s16le", "-"], capture_output=True, **flags).stdout; s = struct.unpack("<%dh" % (len(s) // 2), s); clicks, i = [], 0
        while i < len(s):
            if abs(s[i]) > 6000: clicks.append(i / 48000); i += 6000
            i += 1
        seen = {v: k / 25 for k, v in reversed(list(enumerate(shown)))}; wrong = [(k, v) for k, v in enumerate(shown) if v != k]
        print("%s, by FFmpeg: %d frames, wrong %d%s | clicks %d, each against its picture (s): %s" % (what, len(shown), len(wrong), ", first " + str(wrong[:3]) if wrong else "", len(clicks), " ".join("%+.3f" % (c - seen.get(10 * j, 99)) for j, c in enumerate(clicks))))
