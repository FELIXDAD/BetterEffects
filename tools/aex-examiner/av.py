"""Add an opt-in AEIO comparison fixture to a fresh BAE Cells kit."""

import pathlib
import shutil
import struct
import sys
import wave

kit = pathlib.Path(sys.argv[1])
if not (kit / "writer.jsx").is_file() or (kit / "av.jsx").exists():
    raise SystemExit("need a fresh writer kit")
with (kit / "pulse.wav").open("xb") as stream, wave.open(stream, "wb") as wav:
    wav.setparams((2, 2, 48000, 54000, "NONE", "not compressed"))
    # Sparse impulses at different offsets, including the first and last frames.
    samples = bytearray(54000 * 4)
    for i in (0, 1, 1999, 2000, 24000, 32767, 32768, 48000, 53999):
        struct.pack_into("<hh", samples, 4 * i, 8192, -4096)
    wav.writeframes(samples)
with (kit / "mode.txt").open("x", encoding="ascii") as mode:
    mode.write("normal")
shutil.copyfile(pathlib.Path(__file__).with_suffix(".jsx"), kit / "av.jsx")
