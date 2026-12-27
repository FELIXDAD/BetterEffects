"""run.py <folder with bae.exe> <out>: two C++ plug-ins, one with the system's runtime and one with its own, on two
layers of one comp; frames with both, one after the other and again; the picture has to be what they paint."""
import json, os, struct, subprocess, sys, zlib
bae, out = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2]); os.makedirs(out, exist_ok=True)
log = os.path.join(out, "plug-ins.txt"); open(log, "w").close()
env = {**os.environ, "BAE_LOG": "warn,bae_aex=info", "BAE_HOME": os.path.join(out, "home"), "TEST_PLUG_IN_LOG": log}
exe = os.path.join(bae, "bae.exe"); project = os.path.join(out, "two.bae")
print("scan:", subprocess.run([os.path.join(bae, "bae-aex-runner.exe"), "scan"], env=env, capture_output=True, text=True).stdout[-300:].strip())
script = """var c = app.project.items.addComp("cpp", 200, 100, 1, 1, 25), names = ["BAE Cpp", "BAE Cpp Own"], said = [];
for (var i = 0; i < 2; i++) { var l = c.layers.addSolid([0, 0, 0], names[i], 100, 100, 1); l.property("Position").setValue([50 + 100 * i, 50]);
  var e = l.property("Effects").addProperty(names[i]); said.push(e ? e.matchName : "none"); }
app.project.save(); said.join(", ");"""
messages = [{"id": 0, "method": "initialize", "params": {"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": "cpp", "version": "1"}}},
            {"method": "notifications/initialized"}, {"id": 1, "method": "tools/call", "params": {"name": "script_run", "arguments": {"source": script}}}]
p = subprocess.run([exe, "mcp", project, "--create", "--permission", "any-layer"], env=env, capture_output=True, timeout=300,
                   input="".join(json.dumps({"jsonrpc": "2.0", **m}) + "\n" for m in messages).encode())
said = [json.loads(l) for l in p.stdout.decode().splitlines()]
print("BAE says:", *[l[28:300] for l in p.stderr.decode("utf-8", "replace").splitlines() if "aex" in l][:12], sep="\n  ")
print("put on:", next(m for m in said if m.get("id") == 1)["result"]["structuredContent"]["output"], "exit", p.returncode)

def pixels(file):
    data = open(file, "rb").read(); at, body = 8, b""
    while at < len(data):
        n, kind = struct.unpack(">I4s", data[at:at + 8]); part = data[at + 8:at + 8 + n]; at += 12 + n
        if kind == b"IHDR": w, h, depth, color = struct.unpack(">IIBB", part[:10])
        if kind == b"IDAT": body += part
    raw = zlib.decompress(body); c = {2: 3, 6: 4}[color]; row, rows, prev, at = w * c, [], bytes(w * c), 0
    for _ in range(h):
        f, line, at = raw[at], bytearray(raw[at + 1:at + 1 + row]), at + 1 + row
        for i in range(row):
            a, b, d = (line[i - c] if i >= c else 0), prev[i], (prev[i - c] if i >= c else 0)
            q = a + b - d; near = min((abs(q - a), 0, a), (abs(q - b), 1, b), (abs(q - d), 2, d))[2]
            line[i] = (line[i] + (0, a, b, (a + b) // 2, near)[f]) & 255
        rows.append(bytes(line)); prev = line
    return lambda x, y: tuple(rows[y][x * c:x * c + 3])
bad = 0
for round in range(3):
    file = os.path.join(out, f"frame{round}_####.png")
    p = subprocess.run([exe, "render", project, "-c", "cpp", "--frames", "0-9", "-o", file], env=env, capture_output=True, text=True, timeout=300)
    at = pixels(file.replace("####", "0005")); got = [at(50, 50), at(150, 50)]; good = got == [(230, 40, 200), (10, 200, 40)] and p.returncode == 0
    bad += not good; print("RESULT", "ok " if good else "BAD", f"round {round}: {got}, exit {p.returncode}", p.stderr[-600:] if not good else "")
text = open(log).read(); print(text[:1800]); print("…", text[-900:])
drew = text.count("drew a frame"); print("RESULT", "ok " if drew >= 20 else "BAD", drew, "frames drawn by them")
sys.exit(1 if bad or drew < 20 else 0)
