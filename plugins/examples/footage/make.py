"""Generate seven original API 1.2 examples. Requires Python 3, ffmpeg and BAE."""

from io import BytesIO
import json
from pathlib import Path
import struct
import subprocess
import sys
import wave
import zlib


def grid():
    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))

    pixels = b"".join(b"\0" + b"".join(
        b"\x18\x31\x5c" if (x // 8 + y // 8) % 2 else b"\x82\xe5\xd1" for x in range(64)
    ) for y in range(64))
    header = struct.pack(">IIBBBBB", 64, 64, 8, 2, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(pixels)) + chunk(b"IEND", b"")


def movie(path):
    frames = bytes(channel for t in range(25) for _ in range(64) for x in range(64)
                   for channel in ((247, 177, 64) if t * 2 <= x < t * 2 + 8 else (24, 49, 92)))
    subprocess.run(["ffmpeg", "-v", "error", "-n", "-f", "rawvideo", "-pix_fmt", "rgb24",
                    "-s", "64x64", "-r", "25", "-i", "-", "-c:v", "libx264",
                    "-pix_fmt", "yuv420p", str(path)], input=frames, check=True)


def clicks(count):
    # A timing signal for practising cuts, 120 beats per minute.
    buf = BytesIO()
    with wave.open(buf, "wb") as w:
        w.setparams((1, 2, 24000, 0, "NONE", ""))
        for beat in range(count):
            amplitude = 12000 if beat == 0 else 7000
            samples = [amplitude * (1 if n % 20 < 10 else -1) * (480 - n) // 480 for n in range(480)]
            w.writeframes(struct.pack("<480h", *samples) + bytes(2 * (12000 - 480)))
    return buf.getvalue()


def triangle():
    vertices = struct.pack("<9f", -1, -1, 0, 1, -1, 0, 0, 1, 0)
    doc = {"asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": [0]}],
           "nodes": [{"mesh": 0}], "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}],
           "accessors": [{"bufferView": 0, "componentType": 5126, "type": "VEC3", "count": 3,
                          "min": [-1, -1, 0], "max": [1, 1, 0]}],
           "bufferViews": [{"buffer": 0, "byteLength": 36}], "buffers": [{"byteLength": 36}]}
    body = json.dumps(doc).encode()
    body += b" " * (-len(body) % 4)
    chunks = struct.pack("<I4s", len(body), b"JSON") + body + struct.pack("<I4s", 36, b"BIN\0") + vertices
    return struct.pack("<4sII", b"glTF", 2, 12 + len(chunks)) + chunks


def exercise(bae, path):
    script = """var c = app.project.items.addComp("Move the square",640,360,1,3,25);
var square = c.layers.addSolid([0.2,0.6,0.9],"Set two position keys",64,64,1);
app.project.save(); c.name;"""
    requests = [
        {"id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {},
                                                     "clientInfo": {"name": "exercise", "version": "1"}}},
        {"method": "notifications/initialized"},
        {"id": 2, "method": "tools/call", "params": {"name": "script_run", "arguments": {"source": script}}},
    ]
    text = "".join(json.dumps(dict(r, jsonrpc="2.0")) + "\n" for r in requests)
    result = subprocess.run([bae, "--safe-mode", "mcp", str(path), "--create", "--permission", "any-layer"],
                            input=text.encode(), stdout=subprocess.PIPE, timeout=90, check=True)
    answers = [json.loads(line) for line in result.stdout.splitlines()]
    if not any(r.get("id") == 2 and "result" in r and not r["result"].get("isError") for r in answers):
        raise RuntimeError("The exercise could not be saved")


def examples(dest, bae):
    def item(kind, en, zh, filename):
        folder = dest / kind
        (folder / "locales").mkdir(parents=True)
        config = f'''schema_version = 1

[plugin]
id = "org.example.footage-{kind}"
version = "1.0.0"
name = "{en}"
api = "1.2"
host = ">=0.2.18"
license = "Apache-2.0"

[[data]]
id = "sample"
kind = "{kind}"
name = "{en}"
file = "{filename}"
'''
        (folder / "bae-plugin.toml").write_text(config, encoding="utf-8")
        (folder / "locales/zh-CN.toml").write_text(f'[data.sample]\nname = "{zh}"\n', encoding="utf-8")
        return folder / filename

    item("picture", "Two-tone grid", "双色网格", "grid.png").write_bytes(grid())
    movie(item("video", "Sliding stripe", "移动色条", "stripe.mp4"))
    item("sound-effect", "Click", "单击声", "click.wav").write_bytes(clicks(1))
    item("music", "Four-count cue", "四拍节拍器", "cue.wav").write_bytes(clicks(4))
    item("model", "Triangle", "三角面", "triangle.glb").write_bytes(triangle())
    item("graphic", "Dot", "圆点", "dot.svg").write_bytes(
        b'<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64">'
        b'<circle cx="32" cy="32" r="28" fill="#287aad"/></svg>')
    exercise(bae, item("tutorial", "Move the square", "移动方块", "move.baez"))


if __name__ == "__main__":
    examples(Path(sys.argv[1]).resolve(), sys.argv[2])
