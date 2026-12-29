"""What was installed from the market is still there after BAE brought itself up to date: an effect that is used in
the project, and a script. Shared by the walks on both systems. `call(tool, arguments)` asks the BAE that runs and
gives its answer (the `result` of tools/call)."""

import base64
import json
import os
import re
import subprocess

EFFECT, SCRIPT = "org.bae.halftone", "org.bae.stagger"
NAMES = "Halftone", "Stagger Layers"
COMP = "Eyes 2"
# A layer with the effect, and none of its values as it comes; one of them moves.
USE = """var c = null; for (var i = 1; i <= app.project.numItems; i++) if (app.project.item(i).name == "%s") c = app.project.item(i);
c.openInViewer(); c.time = 10 / 24;
var s = c.layers.addSolid([0.2, 0.5, 0.9], "Market", c.width, c.height, 1); s.property("Transform").property("Opacity").setValue(60);
var e = s.property("Effects").addProperty("Halftone");
e.property(1).setValue(2); e.property(2).setValue(17.5); e.property(3).setValueAtTime(0, 10); e.property(3).setValueAtTime(1, 80);
e.property(5).setValue(35); e.name;""" % COMP
VALUES = """var c = app.project.activeItem, e = c.layer("Market").property("Effects").property(1), out = [e.matchName, e.enabled];
for (var i = 1; i <= 8; i++) { var p = e.property(i); out.push(p.name + " " + p.valueAtTime(10 / 24, false) + " keys " + p.numKeys); }
"VALUES[" + out.join("; ") + "]";"""


STARTS = """var c = app.project.activeItem, out = []; for (var i = 1; i <= c.numLayers; i++) { c.layer(i).selected = %s; out.push(c.layer(i).name + " " + Math.round(c.layer(i).startTime * 24)); }
"STARTS[" + out.join("; ") + "]";"""


def use_script(call):
    """The script from the market moves the layers of the comp, one frame each. Where they begin, before and after."""
    starts = lambda: (re.search(r"STARTS\[(.*?)\]", script(call, STARTS % "true")) or [None, None])[1]  # noqa: E731
    before, said = starts(), json.dumps(call("plugin_org_bae_stagger_down", {}))[:200]
    after = starts()
    script(call, STARTS % "false")
    return before, after, said


def install(exe, env):
    """From the market, with the command line of that BAE."""
    said = []
    for plugin in (EFFECT, SCRIPT):
        command = [exe, "plugin", "install", plugin, "--json"]
        for _ in range(2):
            done = subprocess.run(command, capture_output=True, text=True, encoding="utf-8", errors="replace", env=env, timeout=180)
            answer = json.loads(done.stdout)
            if answer["status"] != "approval_required":
                break
            command += ["--approve", answer["approval"]]
        said.append(f"{plugin} {answer['status']} from {(answer.get('origin') or {}).get('catalog')}")
    return said


def listed(exe, env):
    """What the command line of that BAE says is installed."""
    done = subprocess.run([exe, "plugin", "list", "--json"], capture_output=True, text=True, encoding="utf-8", errors="replace", env=env, timeout=180)
    # (`inactive`: another copy of it is the one that is used: what the user installed, and what comes with BAE since 0.2.8.)
    return sorted(f"{p['id']} {p['version']} {p['status']}" for p in json.loads(done.stdout)["plugins"] if p["id"] in (EFFECT, SCRIPT) and p["status"] != "inactive")


def script(call, source):
    return json.dumps(call("script_run", {"source": source}), ensure_ascii=False)


def values(call):
    found = re.search(r"VALUES\[(.*?)\]", script(call, VALUES))
    return found[1] if found else None


def picture(call, file):
    """The frame as BAE draws it, in full size: its pixels."""
    from_bae = call("render_frame", {"comp": "/Eyes_2", "frame": 10, "scale": 1})
    data = next(base64.b64decode(c["data"]) for c in from_bae["content"] if c.get("type") == "image")
    with open(file, "wb") as to:
        to.write(data)
    return pixels(data)


def pixels(png):
    """Width, height and the bytes of each line of a PNG, without the filters it was packed with."""
    import struct
    import zlib

    at, packed, size = 8, b"", None
    while at < len(png):
        length, kind = struct.unpack(">I4s", png[at:at + 8])
        if kind == b"IHDR":
            size = struct.unpack(">IIBBBBB", png[at + 8:at + 21])
        if kind == b"IDAT":
            packed += png[at + 8:at + 8 + length]
        at += 12 + length
    raw, bytes_per = zlib.decompress(packed), {0: 1, 2: 3, 4: 2, 6: 4}[size[3]] * size[2] // 8
    line, out, last = size[0] * bytes_per, bytearray(), bytearray(size[0] * bytes_per)
    for y in range(size[1]):
        kind, now = raw[y * (line + 1)], bytearray(raw[y * (line + 1) + 1:(y + 1) * (line + 1)])
        for x in range(line):
            a, b, c = now[x - bytes_per] if x >= bytes_per else 0, last[x], last[x - bytes_per] if x >= bytes_per else 0
            if kind == 1: add = a
            elif kind == 2: add = b
            elif kind == 3: add = (a + b) // 2
            elif kind == 4:
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                add = a if pa <= pb and pa <= pc else b if pb <= pc else c
            else: add = 0
            now[x] = (now[x] + add) & 255
        out += now
        last = now
    return size[0], size[1], bytes(out)


def differ(one, other):
    """How many pixels are not the same, and by how much at most."""
    if one[:2] != other[:2]:
        return f"{one[:2]} and {other[:2]} pixels"
    n = len(one[2]) // (one[0] * one[1])
    far = [max(abs(a - b) for a, b in zip(one[2][i:i + n], other[2][i:i + n])) for i in range(0, len(one[2]), n)]
    return sum(1 for d in far if d), max(far)


def once(exe, env, folder, results):
    """What came with BAE is there once: the files of the market, and what the command line lists."""
    import collections
    market = next((os.path.join(folder, p) for p in ("market", "Contents/Resources/market") if os.path.isdir(os.path.join(folder, p))), None)
    parts = {name: sorted(os.listdir(os.path.join(market, name))) for name in ("packages", "built-in") if os.path.isdir(os.path.join(market, name))} if market else {}
    inside = {re.sub(r"-[\d.]+\.baeplugin$", "", n) for n in parts.get("packages", [])} & set(parts.get("built-in", []))
    print("market:", {name: len(files) for name, files in parts.items()}, "| packages of what is built in now, still there:", sorted(inside) or "none", flush=True)
    done = subprocess.run([exe, "plugin", "list", "--json"], capture_output=True, text=True, encoding="utf-8", errors="replace", env=env, timeout=180)
    all = json.loads(done.stdout)["plugins"]
    print("there, but another copy is used:", [f"{p['id']} {p['version']}" for p in all if p["status"] == "inactive"] or "none", flush=True)
    ids = collections.Counter(p["id"] for p in all if p["status"] != "inactive")
    twice = [i for i, n in ids.items() if n > 1]
    results.add(not twice, f"no plug-in is there twice: {len(ids)} plug-ins, twice {twice or 'none'}")
