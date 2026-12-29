"""roto.py <bae> <out> [test|many]: the scene of roto_follows_a_moving_subject in the finished program: does the matte follow, and what does a stroke change
that lies on what is on its side already? Frame 6, against the same comp without it. Standard Python alone."""
import json, os, struct, subprocess, sys, time, zlib
bae, out, what = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2]), (sys.argv[3:] + ["test"])[0]; os.makedirs(out, exist_ok=True); W, H = 480, 270
project = os.path.join(out, "roto.bae"); os.path.exists(project) and os.remove(project)
p = subprocess.Popen([bae, "--safe-mode", "--log", "info", "mcp", project, "--create", "--permission", "any-layer"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=open(os.path.join(out, "bae.txt"), "wb"), env={**os.environ, "HOME": os.path.join(out, "home"), "BAE_HOME": os.path.join(out, "home")})
n = 0
def ask(method, params):
    global n
    n += 1; p.stdin.write(json.dumps({"jsonrpc": "2.0", "id": n, "method": method, "params": params}).encode() + b"\n"); p.stdin.flush()
    for line in p.stdout:
        a = json.loads(line)
        if a.get("id") == n: return a
    raise SystemExit("BAE ended")
ask("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "roto", "version": "1"}}); p.stdin.write(b'{"jsonrpc":"2.0","method":"notifications/initialized"}\n')
def tool(name, **a):
    r = ask("tools/call", {"name": name, "arguments": a})
    if "error" in r or r["result"].get("isError"): raise SystemExit("%s: %s" % (name, json.dumps(r)[:600]))
    return r["result"]
def script(s):
    o = tool("script_run", source=s)["structuredContent"]["output"]
    if o.get("error"): raise SystemExit(str(o["error"])[:400])
    return o.get("result")
def alpha(path):
    """The alpha of a PNG with 8 bits and four channels."""
    end = time.time() + 60
    while True:
        try: d = open(path, "rb").read(); assert d.endswith(b"IEND\xaeB`\x82"); break
        except (OSError, AssertionError):
            if time.time() > end: raise
            time.sleep(.05)
    at, z = 8, b""
    while at < len(d):
        size, kind = struct.unpack(">I4s", d[at:at + 8]); body = d[at + 8:at + 8 + size]; at += 12 + size
        if kind == b"IHDR": w, h, bits, color = struct.unpack(">IIBB", body[:10]); assert (w, h, bits, color) == (W, H, 8, 6), (w, h, bits, color)
        if kind == b"IDAT": z += body
    raw, line, rows, last = zlib.decompress(z), W * 4 + 1, [], bytearray(W * 4)
    for y in range(H):
        f, r = raw[y * line], bytearray(raw[y * line + 1:(y + 1) * line])
        for i in range(W * 4):
            a, b, c = (r[i - 4] if i > 3 else 0), last[i], (last[i - 4] if i > 3 else 0)
            if f == 1: r[i] = r[i] + a & 255
            elif f == 2: r[i] = r[i] + b & 255
            elif f == 3: r[i] = r[i] + (a + b) // 2 & 255
            elif f == 4: q = a + b - c; r[i] = r[i] + min((a, b, c), key=lambda v: abs(q - v)) & 255
        rows.append(r); last = r
    return [bytes(r[3::4]) for r in rows]

def part(x, y):
    dx, dy = x - 240, y - 60
    return dx * dx + (dy + 8) ** 2 < 18 * 18 or abs(dx) < 26 and 10 <= dy < 80 or 3 <= abs(dx) < 22 and 80 <= dy < 160
truth = [[part(i, j) for i in range(W)] for j in range(H)]
def overlap(a):
    both = either = 0
    for j in range(H):
        for i in range(W): got = a[j][i] > 127; both += truth[j][i] and got; either += truth[j][i] or got
    return both / either
png = os.path.join(os.path.dirname(os.path.abspath(__file__)), "person.png")
V = {"plain": None}
for f in (0, 6):
    for r in (4, 10):
        for g in (-3, 1.5, 3.5, 7.5): V["f%d_r%d_g%s" % (f, r, str(g).replace(".", "_").replace("-", "m"))] = (f, r, g, [[266 + r - g, 90], [266 + r - g, 125]])
names = list(V)
script("var P = app.project, it = P.importFile(new ImportOptions(new File(%s))), N = %s; for (var k = 0; k < N.length; k++) { var c = P.items.addComp('m_' + N[k], 480, 270, 1, 1, 30); c.layers.add(it).name = 'cut'; } 'ok';" % (json.dumps(png.replace("\\", "/")), json.dumps(names)))
def found(prefix):
    text = "".join(c.get("text", "") for c in tool("prim_find", prim_type="Layer", limit=500)["content"]); return [m["path"] for m in json.loads(text)["matches"] if m["path"].startswith(prefix)]
for k in names:
    here = found(f"/comps/m_{k}/"); assert len(here) == 1, (k, here)
    tool("roto_stroke", layer=here[0], time=0, radius=4.0, background=False, points=[[240., 50.], [234., 210.]])
    if V[k]: f, r, g, ends = V[k]; tool("roto_stroke", layer=here[0], time={"frame": f}, radius=float(r), background=True, points=ends)
def shot(k, f):
    q = os.path.join(out, f"{k}_{f}.png"); os.path.exists(q) and os.remove(q)
    script("var c; for (var i = 1; i <= app.project.numItems; i++) if (app.project.item(i).name == %s) c = app.project.item(i); c.saveFrameToPng(%d / 30, new File(%s)); 'ok'" % (json.dumps("m_" + k), f, json.dumps(q.replace("\\", "/")))); return alpha(q)
print("without a second stroke: frame 0 overlap %.3f, frame 6 %.3f" % (overlap(shot("plain", 0)), overlap(shot("plain", 6))))
for k in names[1:]: f, r, g, _ = V[k]; print(f"background stroke on frame {f}, radius {r}, reaches {g:+} px into the person: overlap {overlap(shot(k, f)):.3f}", flush=True)
p.stdin.close(); p.wait(60)
