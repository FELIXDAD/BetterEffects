"""Synthetic LRdr layout from bae-interop-ae/tests/aep/render_queue.rs (#3395).
Only touches our freshly created two-composition fixture.
"""
import struct


def u32(value):
    return struct.pack(">I", value)


def chunk(tag, data):
    return tag + u32(len(data)) + data + b"\x9b" * (len(data) % 2)


def header(count):
    return b"\0" * 8 + u32(count) * 2 + u32(2246) + u32(0) + u32(count) * 2 + b"\0" * 20


def fixture(ids):
    entries = b""
    items = b"LItm"
    routes = u32(5 * len(ids))
    for index, key in enumerate(ids):
        entries += bytes(8) + u32(key) + bytes(2234)
        routes += b"".join(u32(f) for f in [0x40000014 if index else 20, 0x80000014, 0xa000008f, 0x80000014, 0xa00000a1])
        items += chunk(b"LIST", b"list" + chunk(b"lhd3", bytes(11) + b"\1" + bytes(40)))
        items += chunk(b"LIST", b"LOm " + chunk(b"xopt", b"KeepOption") + chunk(b"xopt", u32(key)))
    table = b"list" + chunk(b"lhd3", header(len(ids))) + chunk(b"ldat", entries)
    queue = b"LRdr" + chunk(b"Rhed", bytes(20)) + chunk(b"Rout", routes)
    return chunk(b"LIST", queue + chunk(b"LIST", table) + chunk(b"LIST", items) + chunk(b"junk", b"keep!"))


def comps(data):
    ids, pos = [], 0
    while (at := data.find(b"idta", pos)) >= 0:
        if data[at+8:at+10] == b"\0\4":
            ids.append(int.from_bytes(data[at+24:at+28], "big"))
        pos = at + 8
    return ids


def extent(data):
    at = data.index(b"LRdr") - 8
    size = int.from_bytes(data[at+4:at+8], "big")
    if data[at:at+4] != b"LIST" or at + 8 + size > len(data):
        raise ValueError(f"unexpected queue chunk at {at}")
    return at, at + 8 + size + size % 2


def insert(file):
    data = file.read_bytes()
    ids = comps(data)
    if len(set(ids)) != 2 or file.name != "Queue.aep" or not data.startswith(b"RIFX"):
        raise ValueError(f"expected a generated two-composition RIFX fixture, got {ids}")
    begin, end = extent(data)
    new = data[:begin] + fixture(ids) + data[end:]
    file.write_bytes(new[:4] + u32(len(new) - 8) + new[8:])


def rows(file):
    data = file.read_bytes()
    a, b = extent(data)
    queue = data[a:b]
    at = queue.index(b"ldat")
    length = int.from_bytes(queue[at+4:at+8], "big")
    ids = [int.from_bytes(queue[i+8:i+12], "big") for i in range(at+8, at+8+length, 2246)]
    if not ids or sorted(ids) != sorted(comps(data)) or queue.count(b"KeepOption") != len(ids):
        raise AssertionError(f"queue IDs {ids}, comps {comps(data)}, outputs {queue.count(b'KeepOption')}")
    return ids
