"""real7.py <bae> <samples> <out>: with the finished program: sounds that were noise, Targa out and in, BMP in. No window."""
import json, math, os, re, shutil, struct, subprocess, sys, zlib
bae, samples, out = (os.path.abspath(a) for a in sys.argv[1:4]); os.makedirs(out, exist_ok=True)
env = {**os.environ, "BAE_HOME": os.environ.get("BAE_HOME") or os.path.join(out, "home")}
W, H = 16, 12
px = [[((x * 16) % 256, (y * 20) % 256, (x * y * 3) % 256, [0, 64, 128, 255][(x + y) % 4]) for x in range(W)] for y in range(H)]
def png(path, alpha):
    raw = b"".join(b"\0" + b"".join(bytes(p if alpha else p[:3]) for p in r) for r in px); chunk = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
    open(path, "wb").write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", W, H, 8, 6 if alpha else 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))
def read_png(path):
    b = open(path, "rb").read(); w, h, d, t = struct.unpack(">IIBB", b[16:26]); n = {2: 3, 6: 4}[t]; z = b""; o = 8
    while o < len(b): l = struct.unpack(">I", b[o:o + 4])[0]; z += b[o + 8:o + 8 + l] if b[o + 4:o + 8] == b"IDAT" else b""; o += 12 + l
    raw = zlib.decompress(z); prev = bytearray(w * n); rows = []
    for y in range(h):
        f = raw[y * (w * n + 1)]; r = bytearray(raw[y * (w * n + 1) + 1:(y + 1) * (w * n + 1)])
        for i in range(len(r)):
            a = r[i - n] if i >= n else 0; c = prev[i - n] if i >= n else 0; u = prev[i]; p = a + u - c
            r[i] = (r[i] + [0, a, u, (a + u) // 2, min((abs(p - a), 0, a), (abs(p - u), 1, u), (abs(p - c), 2, c))[2]][f]) & 255
        rows.append([tuple(r[i * n:i * n + n]) + ((255,) if n == 3 else ()) for i in range(w)]); prev = r
    return rows
def read_tga(path):
    b = open(path, "rb").read(); kind, w, h, bits, d = b[2], *struct.unpack("<HH", b[12:16]), b[16], b[17]; n = bits // 8; o = 18 + b[0]; raw = b""
    if kind == 2: raw = b[o:o + w * h * n]
    else:
        while len(raw) < w * h * n: c = b[o]; k = (c & 127) + 1; raw += b[o + 1:o + 1 + n] * k if c & 128 else b[o + 1:o + 1 + n * k]; o += 1 + (n if c & 128 else n * k)
    rows = [[(raw[i + 2], raw[i + 1], raw[i]) + ((raw[i + 3],) if n == 4 else (255,)) for i in range(y * w * n, (y + 1) * w * n, n)] for y in range(h)]
    return (kind, bits), rows if d & 32 else rows[::-1]
def bmp(path): open(path, "wb").write(b"BM" + struct.pack("<IHHI", 54 + W * H * 4, 0, 0, 54) + struct.pack("<IiiHHIIiiII", 40, W, H, 1, 32, 0, W * H * 4, 0, 0, 0, 0) + b"".join(bytes((p[2], p[1], p[0], p[3])) for r in reversed(px) for p in r))
def script(path, source):
    ask = [{"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "real7", "version": "1"}}}, {"jsonrpc": "2.0", "method": "notifications/initialized"}, {"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "script_run", "arguments": {"source": source}}}]
    agent = subprocess.Popen([bae, "--safe-mode", "mcp", path, "--create", "--permission", "any-layer"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, env=env); said = None
    for one in ask:
        agent.stdin.write(json.dumps(one).encode() + b"\n"); agent.stdin.flush()
        while one.get("id") and (line := agent.stdout.readline()):
            answer = json.loads(line)
            if answer.get("id") == one["id"]: said = answer; break
    agent.stdin.close(); agent.wait(90); return json.dumps(said, ensure_ascii=False)
def project(name, files):
    path = os.path.join(out, name + ".bae"); shutil.rmtree(path, ignore_errors=True)
    source = "var said = [], files = %s; for (var i = 0; i < files.length; i++) { try { var f = app.project.importFile(new ImportOptions(new File(files[i][1]))), c = app.project.items.addComp(files[i][0], f.hasVideo ? f.width : 64, f.hasVideo ? f.height : 48, 1, 1, 25); if (files[i][2] && f.mainSource.hasAlpha) { f.mainSource.alphaMode = AlphaMode.STRAIGHT; } c.layers.add(f); said.push(files[i][0] + ' in: sound ' + f.hasAudio + ' alpha ' + f.mainSource.hasAlpha); } catch (e) { said.push(files[i][0] + ' REFUSED ' + e.toString()); } } app.project.save(new File(%s)); said.join('|');" % (json.dumps([[n, p.replace("\\", "/"), a] for n, p, a in files]), json.dumps(path.replace("\\", "/")))
    said = script(path, source); told = re.findall(r"([\w.\-]+ (?:in: sound \w+ alpha \w+|REFUSED [^|\"\\]*))", said); print("\n".join("  " + t for t in dict.fromkeys(told)) or said[:600], flush=True); return path
def render(path, comp, to, *more):
    done = subprocess.run([bae, "--safe-mode", "render", path, "--comp", comp, "-o", to, *more], capture_output=True, text=True, env=env, encoding="utf8", errors="replace"); return done.returncode, (done.stdout + done.stderr)[-200:].replace("\n", " ")
def tone(path):
    b = open(path, "rb").read(); f = b.index(b"fmt "); ch, rate = struct.unpack("<HI", b[f + 10:f + 16]); bits = struct.unpack("<H", b[f + 22:f + 24])[0]; d = b.index(b"data") + 8; s = struct.unpack("<%dh" % ((len(b) - d) // 2), b[d:]) if bits == 16 else None
    s = [v / 32768 for v in s[::ch]][:rate // 2]; e = sum(v * v for v in s); a = sum(v * math.sin(i * 440 * math.tau / rate) for i, v in enumerate(s)); c = sum(v * math.cos(i * 440 * math.tau / rate) for i, v in enumerate(s)); level = math.sqrt(e / len(s)); return level, 2 * (a * a + c * c) / (len(s) * e) if e else 0
bad = 0
names = sorted(os.listdir(samples)); print("== sounds", flush=True); path = project("Sounds", [(n, os.path.join(samples, n), 0) for n in names])
for n in names:
    to = os.path.join(out, n + ".wav"); code, said = render(path, n, to, "--frames", "all", "-f", "wav")
    if code or not os.path.exists(to): print(f"  {n:24} nothing to hear: {'not imported' if 'not found' in said else said[:110]}"); continue
    level, part = tone(to); word = "silent" if level < 1e-4 else "the tone" if part > 0.8 else "NOISE"; bad += word == "NOISE"; print(f"  {n:24} {word:9} level {level:.3f}, {part * 100:.0f} % of it is the tone", flush=True)
print("== pictures", flush=True); png(os.path.join(out, "a.png"), True); bmp(os.path.join(out, "b.bmp")); path = project("Out", [("Pic", os.path.join(out, "a.png"), 1)])
far = lambda a, b: max(abs(x - y) for r, s in zip(a, b) for p, q in zip(r, s) for x, y in zip(p, q))
matted = [[tuple(round(c * p[3] / 255) for c in p[:3]) + (p[3],) for p in r] for r in px]; back = []
for name, more, want, kind in (("rle32", ["--compression", "rle", "--alpha", "straight"], None, (10, 32)), ("plain32", ["--alpha", "premultiplied"], matted, (2, 32))):
    code, said = render(path, "Pic", os.path.join(out, name + "_[####].tga"), "--frames", "0-2", "-f", "tga", *more); first = os.path.join(out, name + "_0001.tga")
    if code or not os.path.exists(first): print("  targa", name, "NOT EXPORTED:", said); bad += 1; continue
    head, got = read_tga(first); want = want or [[p if p[3] else got[y][x] for x, p in enumerate(r)] for y, r in enumerate(px)]; d = far(got, want); ok = head == kind and d <= 1; bad += not ok; print(f"  targa out {name}: type and bits {head}, farthest {d} of 255 {'ok' if ok else 'BAD'}"); back.append((name, first, 1))
path = project("In", back[:1] + [("bmp", os.path.join(out, "b.bmp"), 0)])
for name, want in (("rle32", px), ("bmp", [[p[:3] + (255,) for p in r] for r in px])):
    to = os.path.join(out, "in-" + name + ".png"); code, said = render(path, name, to, "--frame", "0", "-f", "png", "--alpha", "straight")
    if code or not os.path.exists(to): print("  ", name, "NOT READ:", said); bad += 1; continue
    got = read_png(to); d = far(got, [[p if p[3] else got[y][x] for x, p in enumerate(r)] for y, r in enumerate(want)]); bad += d > 1; print(f"  {name} in: farthest {d} of 255 {'ok' if d <= 1 else 'BAD'}")
print("RESULT", "ok" if not bad else f"BAD {bad}"); sys.exit(bool(bad))
