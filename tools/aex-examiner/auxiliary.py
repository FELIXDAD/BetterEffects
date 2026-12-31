"""Two tiny, deterministic inputs for examiner cases 81 (EXR) and 82 (audio)."""
from pathlib import Path
import struct
import sys
import wave


def exr(width=16, height=4):
    def attr(name, kind, value):
        return name + b"\0" + kind + b"\0" + struct.pack("<I", len(value)) + value

    # A single uncompressed scanline part. Keep the integer ID above float precision.
    values = {"A": 1., "R": 0.25, "G": 0.5, "B": 0., "Z": 42.5, "ObjectID": 16777217,
              "Normal.X": 0.5, "Normal.Y": -0.5, "Normal.Z": 0.,
              "Motion.X": 2., "Motion.Y": -1.}
    channels = bytearray()
    row = bytearray()
    for name, value in sorted(values.items()):
        integer = isinstance(value, int)
        channels.extend(name.encode() + b"\0" + struct.pack("<i4xii", 0 if integer else 2, 1, 1))
        row.extend(struct.pack("<I" if integer else "<f", value) * width)
    window = struct.pack("<4i", 0, 0, width - 1, height - 1)
    data = struct.pack("<II", 20000630, 2)
    data += attr(b"channels", b"chlist", channels + b"\0")
    data += attr(b"compression", b"compression", b"\0")
    for name in (b"dataWindow", b"displayWindow"):
        data += attr(name, b"box2i", window)
    data += attr(b"lineOrder", b"lineOrder", b"\0")
    data += attr(b"pixelAspectRatio", b"float", struct.pack("<f", 1.))
    data += attr(b"screenWindowCenter", b"v2f", bytes(8))
    data += attr(b"screenWindowWidth", b"float", struct.pack("<f", 1.)) + b"\0"
    start = len(data) + height * 8
    data += b"".join(struct.pack("<Q", start + y * (8 + len(row))) for y in range(height))
    return data + b"".join(struct.pack("<ii", y, len(row)) + row for y in range(height))


if __name__ == "__main__":
    folder = Path(sys.argv[1])
    with (folder / "channels.exr").open("xb") as file:
        file.write(exr())
    with (folder / "channels-odd.exr").open("xb") as file:
        file.write(exr(17, 5))
    with (folder / "sound.wav").open("xb") as file, wave.open(file, "wb") as w:
        w.setparams((2, 2, 48000, 0, "NONE", ""))
        w.writeframes(struct.pack("<hh", 8192, -4096) * 4800)
