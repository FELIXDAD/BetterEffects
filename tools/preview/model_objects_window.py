"""Run against a fresh Better --safe-mode window with BETTER_TOUR set."""
import json
from pathlib import Path
import struct
import sys
import tempfile

from blend_window import gesture, keys, open_scene, view
from transfer_window import click, inspect, send


def fixture(folder):
    vertices = [-.16, -.16, 0, .16, -.16, 0, .16, .16, 0, -.16, .16, 0]
    binary = struct.pack("<12f6H", *vertices, 0, 1, 2, 2, 3, 0)
    trial = {
        "asset": {"version": "2.0"}, "scenes": [{"nodes": [0]}], "scene": 0,
        "nodes": [
            {"name": "Rig", "children": [1, 2],
             "extras": {"rim_collections": json.dumps([["Chassis"]])}},
            {"name": "LeftWheel", "translation": [-.8, 0, 0], "mesh": 0},
            {"name": "RightWheel", "translation": [.8, 0, 0], "mesh": 0},
        ],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "indices": 1, "material": 0}]}],
        "materials": [{"name": "Rim", "doubleSided": True}],
        "buffers": [{"byteLength": len(binary)}],
        "bufferViews": [{"buffer": 0, "byteLength": 48},
                        {"buffer": 0, "byteOffset": 48, "byteLength": 12}],
        "accessors": [{"bufferView": 0, "componentType": 5126, "count": 4, "type": "VEC3"},
                      {"bufferView": 1, "componentType": 5123, "count": 6, "type": "SCALAR"}],
    }
    data = json.dumps(trial).encode()
    data += b" " * (-len(data) % 4)
    output = Path(folder) / "objects.glb"
    output.write_bytes(struct.pack("<4sIII4s", b"glTF", 2, 28 + len(data) + len(binary),
                                   len(data), b"JSON") + data
                       + struct.pack("<I4s", len(binary), b"BIN\0") + binary)
    return output


def verify(folder):
    x, y = open_scene()["origin"]
    send(f"drop {x} {y} {fixture(folder)}", 1.8)
    base = inspect()
    parts = base["blend"]["imported"]
    assert parts, base["items"]
    assert {"Chassis", "Rig", "LeftWheel", "RightWheel"} <= {v[0] for v in base["labels"]}
    print("PASS imported collection, parent and mesh rows", flush=True)
    nodes = parts["nodes"]
    assert [n[0] for n in nodes] == ["/Rig/LeftWheel", "/Rig/RightWheel"]
    click(tuple(nodes[0][1]))
    assert [k["name"] for k in view()["imported"]["selection"]] == ["LeftWheel"]
    live = keys("G", "X", "key-1")["imported"]
    assert live["nodes"][0] != nodes[0] and live["nodes"][1] == nodes[1], live
    moved = keys("Enter")["imported"]
    assert moved["nodes"] == live["nodes"], moved
    assert keys("Cmd+Z")["imported"]["nodes"] == nodes
    print("PASS pick, transform preview, commit, undo", flush=True)
    click(tuple(nodes[1][1]))
    local = keys("F22")["imported"]
    assert local["nodes"][0][2] and not local["nodes"][1][2], local
    assert keys("F22")["imported"]["nodes"] == nodes
    hidden = keys("H")["imported"]
    assert hidden["nodes"][1][2] and not hidden["nodes"][0][2], hidden
    assert keys("alt-H")["imported"]["nodes"] == nodes
    print("PASS local view, hide and unhide", flush=True)
    click(tuple(nodes[0][1]))
    send("shift-click %d %d" % tuple(nodes[1][1]))
    assert len(view()["imported"]["selection"]) == 2
    both = keys("G", "Z", "key-1", "Enter")["imported"]
    assert all(n != m for n, m in zip(both["nodes"], nodes)), both
    assert keys("Cmd+Z")["imported"]["nodes"] == nodes
    print("PASS shift-select and one undo for both parts", flush=True)


def verify_details(folder):
    """Use a separate fresh window for the narrower controls and frame check."""
    x, y = open_scene()["origin"]
    send(f"drop {x} {y} {fixture(folder)}", 1.8)
    base = view()
    a, b = base["imported"]["nodes"][0][1]
    send("B")
    chosen = gesture("", (a - 19, b - 19), (a + 19, b + 19))
    assert [s["name"] for s in chosen["imported"]["selection"]] == ["LeftWheel"]
    click((a, b))
    frame = keys("F25")
    u, v = frame["imported"]["nodes"][0][1]
    assert abs(u - x) < 36 and abs(v - y) < 36, frame
    print("PASS one-wheel box and keypad frame", flush=True)

    def labels():
        return [(name, x, y) for name, x, y in inspect()["labels"] if x > base["body"][2]]

    # The eighth Properties tab in the default preview-tour layout.
    header = next(y for t, _, y in labels() if t in ("Properties", "属性"))
    click((base["body"][2] + 23, header + 240))
    fields = labels()
    title = next(y for t, _, y in fields if t.endswith("· Rim"))
    n, m = next((x, y) for t, x, y in fields if y > title and t.startswith("1.0"))
    for action, offset in [("move", 0), ("down", 0), ("move", -12), ("move", -32), ("up", -32)]:
        send(f"{action} {int(n) + offset} {int(m)}", 0.15)
    changed, = view()["imported"]["edits"]
    assert changed["source"]["name"] == "LeftWheel"
    slot, = changed["materials"]
    assert slot["key"]["name"] == "Rim" and slot["metallic"] < 1
    assert not keys("Cmd+Z")["imported"]["edits"]
    print("PASS edit one instance's material and undo", flush=True)

    def rows():
        return {name: (x, y) for name, x, y in labels() if y < header - 16}

    initial = rows()
    click(initial["Chassis"])
    closed = rows()
    assert "LeftWheel" not in closed and "Rig" not in closed
    click(initial.get("搜索") or initial["Search"])
    send("text right", 0.35)
    result = rows()
    assert {"RightWheel", "Rig", "Chassis"} <= result.keys() and "LeftWheel" not in result
    click(result["RightWheel"])
    assert view()["imported"]["selection"][0]["name"] == "RightWheel"
    print("PASS collapse, search with parent and outliner click", flush=True)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as work:
        (verify_details if "--details" in sys.argv else verify)(work)
