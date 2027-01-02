"""Exercise the 1440x900 Orbit demo in an isolated preview-tour window.

Run from the repository root with BETTER_TOUR pointing to the same event file as
the test process. Only this process's egui event stream is used. The file names
for the test fixtures, including their parent directory, must be space-free.
"""

import json
import os
from pathlib import Path
import shutil
import struct
import tempfile
import time
import zlib


EVENT = Path(os.environ["BETTER_TOUR"])
STATUS = EVENT.with_suffix(".status.json")


def send(action, pause=0.16):
    message = f"{time.time_ns()} {action}"
    tmp = EVENT.with_suffix(".next")
    tmp.write_text(message)
    tmp.replace(EVENT)
    time.sleep(pause)
    return message


def inspect():
    request = send("inspect", 0.05)
    for _ in range(90):
        try:
            state = json.loads(STATUS.read_text())
            if state["request"] == request:
                return state
        except (ValueError, OSError):
            pass
        time.sleep(0.05)
    raise RuntimeError(f"No response to {request}")


def switch(index):
    send(str(index), 0.72)
    state = inspect()
    faces = ["motion", "draw", "edit", "photo", "leonardo", "blend"]
    assert state["workspace"] == faces[index - 1], state["workspace"]
    return state


def click(point):
    send("click %d %d" % point, 0.28)


def items(state, kind):
    return [item for item in state["items"] if item[0] == kind]


def undo(before):
    send("Cmd+Z", 0.47)
    after = inspect()
    assert sorted(after["items"]) == sorted(before["items"]), "Not one undo step"


def drag(point, target, *, alt=False, via=None):
    send("move %d %d" % point)
    send("down %d %d" % point)
    send("move %d %d" % (point[0] + 15, point[1] + 2))
    try:
        if via:
            send("move 1418 44", 0.80)
            choices = inspect()
            names = [name for name, _, _ in choices["labels"] if name.startswith("Better")]
            assert len(names) >= 6, names
            send("move %d 93" % (770 + 119.3 * (via - 1)), 0.88)
            assert inspect()["drag"] == choices["drag"]
        prefix = "alt-" if alt else ""
        send(prefix + "move %d %d" % target)
        source = inspect()["drag"]
        assert source and len(source) == 1, source
    finally:
        send(("alt-" if alt else "") + "up %d %d" % target, 0.4)
    return source[0], inspect()


def projects():
    before = switch(1)
    # A title is generated artwork with no external source to replace.
    _, denied = drag((55, 267), (167, 742), alt=True)
    assert denied["items"] == before["items"]
    print("PASS Alt rejected on a text layer", flush=True)
    for src, row in (("/drawings/", 267), ("/photos/", 286)):
        before = switch(1)
        for target in [(220, 815), (680, 342), (176, 776 if row == 267 else 759)]:
            alt = target[0] == 176
            path, result = drag((55, row), target, alt=alt)
            old, new = items(before, "Layer"), items(result, "Layer")
            assert path.startswith(src)
            assert len(new) == len(old) + (0 if alt else 1)
            assert any(item[3] == path and item not in old for item in new)
            print("PASS motion", src, target, flush=True)
            undo(before)
    for face in [3, 5]:
        before = switch(face)
        track = next(y for text, _, y in before["labels"] if text == "V2")
        for i, kind in enumerate(["Drawing", "Photo"]):
            point = (68, 589 + 24 * i) if face == 3 else (165, 140 + 119 * i)
            path, result = drag(point, (895, track))
            doc = items(before, kind)[0]
            assert path == doc[1] and any(c[3] == path for c in items(result, "Clip"))
            print("PASS timeline", face, kind, flush=True)
            undo(before)
            path, result = drag(point, (436, 225))
            assert path == doc[1]
            assert any(doc[2] in text and x < 640 and 45 <= y <= 102
                       for text, x, y in result["labels"])
            print("PASS source", face, kind, flush=True)


def parts():
    for src, tab, row, kind, destination in [
        (2, (1268, 78), (1275, 112), "ArtLayer", 3),
        (2, (1324, 78), (1257, 114), "Artboard", 5),
        (4, (1140, 444), (1231, 561), "PhotoLayer", 1),
    ]:
        switch(src)
        click(tab)
        click(row)
        before = inspect()
        source = items(before, kind)[0][1]
        send("Cmd+C", 0.3)
        for face in [1, 3, 5]:
            switch(face)
            send("Cmd+V", 0.52)
            placed = "Layer" if face == 1 else "Clip"
            assert any(item[3] == source for item in items(inspect(), placed))
            print("PASS paste", kind, face, flush=True)
            undo(before)
        switch(src)
        target = {1: (220, 797), 3: (901, 666), 5: (541, 643)}[destination]
        path, result = drag(row, target, via=destination)
        assert path == source
        assert any(item[3] == path for item in result["items"])
        print("PASS switch while dragging", kind, destination, flush=True)
        undo(before)


def files(folder):
    assert " " not in str(folder)
    shutil.copyfile("crates/bae-interop-ai/tests/data/illustrator/basic.ai", folder / "Shapes.ai")
    shutil.copyfile("crates/bae-interop-psd/tests/fixtures/art.psd", folder / "Pixels.psd")
    (folder / "Rings.svg").write_text(
        '<svg xmlns="http://www.w3.org/2000/svg" width="216" height="144">'
        '<g transform="translate(5,2)"><circle cx="64" cy="68" r="44" fill="#70f086"/>'
        '<path d="M32 80L55 52L46 95Z" fill="#d77" opacity=".6"/></g></svg>'
    )

    def chunk(key, data):
        return struct.pack(">I", len(data)) + key + data + struct.pack(">I", zlib.crc32(key + data))

    raw = (b"\0" + b"\x77\x44\xde\x88" * 64) * 48
    (folder / "Glass.png").write_bytes(
        b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 64, 48, 8, 6, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b"")
    )
    data = b"0.3 0.6 0.8 rg 12 16 24 48 re f\n"
    pdf = b"%PDF-1.6\n"
    offsets = []
    for i, body in enumerate([
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 64 96] /Resources << >> /Contents 4 0 R >>",
        b"<< /Length %d >>\nstream\n" % len(data) + data + b"endstream",
    ], start=1):
        offsets.append(len(pdf))
        pdf += b"%d 0 obj\n" % i + body + b"\nendobj\n"
    xref = len(pdf)
    pdf += b"xref\n0 5\n0000000000 65535 f \n"
    pdf += b"".join(b"%010d 00000 n \n" % v for v in offsets)
    pdf += b"trailer << /Size 5 /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n" % xref
    (folder / "Paper.pdf").write_bytes(pdf)
    return sorted(folder.iterdir())


def drops(folder):
    paths = files(folder)
    for face, project, targets in [
        (1, (70, 450), [("Layer", 660, 330), ("Layer", 246, 787)]),
        (2, (1282, 260), [("Drawing", 552, 302)]),
        (3, (90, 708), [("Clip", 968, 647), ("Clip", 946, 256), ("Source", 488, 204)]),
        (4, (1270, 675), [("Drawing", 614, 330)]),
        (5, (154, 273), [("Clip", 556, 645), ("Clip", 917, 238), ("Source", 470, 203)]),
        (6, (122, 313), [("Layer", 631, 348), ("Layer", 763, 807)]),
    ]:
        for where, x, y in [("Project", *project), *targets]:
            state = switch(face)
            if where == "Project" and face in [2, 4]:
                click(next((a, b) for name, a, b in state["labels"]
                           if name in ("项目", "Project") and a > 1000))
            before = inspect()
            send(f"drop {x} {y} " + " ".join(map(str, paths)), 0.75)
            after = inspect()
            new = [e for e in after["items"] if e not in before["items"]]
            names = {e[2] for e in new}
            for p in paths:
                assert p.name in names or p.stem in names, (face, where, p, names)
            if where in ("Layer", "Clip"):
                assert sum(e[0] == where for e in new) == 5, (face, where, new)
            if where == "Drawing":
                assert sum(e[0] == "Drawing" for e in new) == 4
            undo(before)
            print("PASS five files and one undo", face, where, x, y, flush=True)

    switch(2)
    send(f"drop 500 292 {folder / 'Rings.svg'}", 0.8)
    click((1268, 78))
    click((1243, 112))
    group = items(inspect(), "ArtGroup")[0][1]
    path, result = drag((1288, 134), (200, 798), via=1)
    assert group == path and any(e[3] == group for e in items(result, "Layer"))
    print("PASS nested group", flush=True)
    send("Cmd+Z", 0.4)
    send("Cmd+Z", 0.4)


if __name__ == "__main__":
    initial = inspect()
    assert (initial["width"], initial["height"]) == (1440, 900)
    assert len(items(initial, "Photo")) == len(items(initial, "Drawing")) == 1
    projects()
    parts()
    with tempfile.TemporaryDirectory(dir=EVENT.parent) as tmp:
        drops(Path(tmp))
