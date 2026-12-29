"""roto.py <bae> <out> [test|many]: the scene of roto_follows_a_moving_subject in the finished program: does the matte follow, and what does a stroke change
that lies on what is on its side already? Frame 6, against the same comp without it. Standard Python alone."""
import json, os, struct, subprocess, sys, time, zlib
bae, out, what = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2]), (sys.argv[3:] + ["test"])[0]; os.makedirs(out, exist_ok=True); W, H = 320, 180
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
corner = lambda f: (40 + 5 * f, 50 + 1.5 * f)
def overlap(a, f):
    x, y = corner(f); both = either = 0
    for j in range(H):
        for i in range(W):
            dx, dy = i + .5 - x, j + .5 - y; truth = 0 <= dx < 50 and 26 <= dy < 70 or 10 <= dx < 40 and 0 <= dy < 26; got = a[j][i] > 127; both += truth and got; either += truth or got
    return both / either
# The scene: a sub comp, and one comp with Object Matte on it for each stroke.
script("""var P = app.project, s = P.items.addComp("sub", 320, 180, 1, 2, 30);
function box(n, c, w, h, x, y, moves) { var l = s.layers.addSolid(c, n, w, h, 1, 2), q = l.property("Transform").property("Position");
  if (!moves) q.setValue([x + w / 2, y + h / 2]); else q.setValuesAtTimes([0, 40 / 30], [[x + w / 2, y + h / 2], [x + w / 2 + 200, y + h / 2 + 60]]); }
box("back", [0.3, 0.5, 0.7], 320, 180, 0, 0); for (var i = 7; i >= 0; i--) box("bar" + i, [0.5, 0.62, 0.4], 9, 180, i * 40 + 7, 0);
box("twin", [0.75, 0.2, 0.15], 40, 40, 250, 20); box("body", [0.75, 0.2, 0.15], 50, 44, 40, 76, 1); box("head", [0.2, 0.12, 0.1], 30, 26, 50, 50, 1); "ok";""")
x, y = corner(6)
strokes = {"plain": None, "test_fore": (4., [[20., 45.], [30., 55.]]), "test_back": (-4., [[90., 60.], [120., 60.]])}
if what == "many":
    for r in (2., 4., 10.):
        for k, (a, b) in enumerate([((90, 60), (120, 60)), ((60, 40), (90, 40)), ((56, 20), (56, 60)), ((-50, 60), (-20, 60)), ((-8, 30), (-8, 60)), ((10, 85), (50, 85)), ((10, 76), (50, 76)), ((150, 60), (180, 60)), ((185, 0), (215, 0)), ((190, -20), (190, 40)), ((60, 0), (90, 20)), ((-60, -50), (200, -50)), ((90, 100), (120, 100)), ((-65, 118), (240, 118)), ((52, 50), (75, 50)), ((130, -30), (130, 100))]):
            strokes[f"back{k}_r{r:.0f}"] = (-r, [list(map(float, a)), list(map(float, b))])
        for k, (a, b) in enumerate([((20, 45), (30, 55)), ((10, 60), (40, 60)), ((25, 30), (25, 65)), ((20, 10), (30, 18))]): strokes[f"fore{k}_r{r:.0f}"] = (r, [list(map(float, a)), list(map(float, b))])
def reach(r, ends, side):
    """How far the stroke gets over the outline onto the other side, in pixels (negative: that far away from it), at frame 6."""
    inside = lambda px, py: 0 <= px < 50 and 26 <= py < 70 or 10 <= px < 40 and 0 <= py < 26
    (ax, ay), (bx, by) = ends; dx, dy = bx - ax, by - ay; best = 1e9
    for j in range(H):
        for i in range(W):
            px, py = i + .5 - x, j + .5 - y
            if inside(px, py) == (side < 0): t = max(0, min(1, ((px - ax) * dx + (py - ay) * dy) / ((dx * dx + dy * dy) or 1))); best = min(best, ((px - ax - t * dx) ** 2 + (py - ay - t * dy) ** 2) ** .5)
    return r - best
if what.startswith("random"):
    import random
    rnd = random.Random(int(what[6:] or 1)); k = 0
    while k < 150:
        side = -1 if k % 3 else 1; r = rnd.choice([2., 3., 4., 6., 9., 14.]); a = [rnd.uniform(-x, W - x), rnd.uniform(-y, H - y)] if side < 0 else [rnd.uniform(0, 50), rnd.uniform(0, 70)]
        t, l = rnd.uniform(0, 6.283), rnd.uniform(3, 90 if side < 0 else 30); import math; ends = [a, [a[0] + l * math.cos(t), a[1] + l * math.sin(t)]]
        if reach(r, ends, side) < -1: strokes[f"r{k}{'b' if side < 0 else 'f'}"] = (side * r, ends); k += 1
names = list(strokes)
script("var P = app.project, s; for (var i = 1; i <= P.numItems; i++) if (P.item(i).name == 'sub') s = P.item(i); var N = %s; for (var k = 0; k < N.length; k++) { var c = P.items.addComp('m_' + N[k], 320, 180, 1, 2, 30); c.layers.add(s).name = 'cut_' + N[k]; } 'ok';" % json.dumps(names))
def found(prefix):
    text = "".join(c.get("text", "") for c in tool("prim_find", prim_type="Layer", limit=500)["content"]); return [m["path"] for m in json.loads(text)["matches"] if m["path"].startswith(prefix)]
path = {}
for k in names:
    here = found(f"/comps/m_{k}/"); assert len(here) == 1, (k, here); path[k] = here[0]
    tool("roto_stroke", layer=path[k], time=0, radius=4.0, background=False, points=[[65., 60.], [65., 110.]])
    if strokes[k]: r, ends = strokes[k]; tool("roto_stroke", layer=path[k], time={"frame": 6}, radius=abs(r), background=r < 0, points=[[x + a, y + b] for a, b in ends])
def shot(k, f):
    q = os.path.join(out, f"{k}_{f}.png"); os.path.exists(q) and os.remove(q)
    script("var c; for (var i = 1; i <= app.project.numItems; i++) if (app.project.item(i).name == %s) c = app.project.item(i); c.saveFrameToPng(%d / 30, new File(%s)); 'ok'" % (json.dumps("m_" + k), f, json.dumps(q.replace("\\", "/")))); return alpha(q)
print("follows:", {f: round(overlap(shot("plain", f), f), 4) for f in (0, 5, 6, 12, 20)}, flush=True)
def compare(k, f, plain):
    a = shot(k, f); off = [(i, j, abs(a[j][i] - plain[j][i]), (a[j][i] > 127) != (plain[j][i] > 127)) for j in range(H) for i in range(W) if a[j][i] != plain[j][i]]
    if not off: return "nothing changes"
    r, (s, e) = strokes[k]; xs, ys = [o[0] for o in off], [o[1] for o in off]
    return f"{len(off)} pixels change, by {max(o[2] for o in off)} of 255 at most, {sum(o[3] for o in off)} change sides; x {min(xs)}-{max(xs)} y {min(ys)}-{max(ys)}; overlap {overlap(a, f):.4f} (without {overlap(plain, f):.4f})"
for f in (6,) if what.startswith("random") else (6, 7):
    plain = shot("plain", f); again = shot("plain", f); print("frame", f, "twice the same:", plain == again)
    for k in names[1:]: print(f"  {k:12} reaches {reach(abs(strokes[k][0]), strokes[k][1], strokes[k][0]):+6.1f} over; {compare(k, f, plain)}", flush=True)
p.stdin.close(); p.wait(60); log = open(os.path.join(out, "bae.txt"), encoding="utf-8", errors="replace").read()
print([l[l.find("GPU device"):][:160] for l in log.split("\n") if "GPU device created" in l], "errors:", sum(" ERROR " in l or " WARN " in l for l in log.split("\n")))
