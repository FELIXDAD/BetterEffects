"""Small fixtures only. No model or GPU required."""

import hashlib
import json
from pathlib import Path
import struct
import tempfile
import unittest
import zipfile

import pack


class PackTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.raw = b"@group(0) @binding(0) var<storage, read> a: array<f32>;"
        key = hashlib.sha256(self.raw).hexdigest()[:16]
        (self.root / "k").mkdir()
        self.path = self.root / "k" / (key + ".wgsl")
        self.path.write_bytes(self.raw)
        self.op = f"op k/{self.path.name} 1 2 3 rgb"

    def test_shader_is_indexed_once_and_bound_in_order(self):
        graph = pack.Graph(self.root)
        graph.buffer("rgb", 16)
        graph.op(self.op.split())
        graph.op(self.op.split())
        self.assertEqual(graph.shaders, [self.raw])
        self.assertEqual(graph.ops[0], struct.pack("<12H", 0, 1, 2, 3, 1, 0, 0, 0, 0, 0, 0, 0))

    def test_bad_dispatch_and_slice_never_reach_the_archive(self):
        graph = pack.Graph(self.root)
        graph.buffer("rgb", 16)
        for op in [self.op + " rgb", self.op.replace(" 1 ", " 0 "),
                   self.op.replace("k/", "../"), self.op.replace("rgb", "missing")]:
            with self.assertRaises(ValueError):
                graph.op(op.split())
        with self.assertRaises(ValueError):
            graph.buffer("weights", 16, 1, pack.WEIGHTS - 4)

    def test_changed_shader_and_unrecognized_weights_are_rejected(self):
        graph = pack.Graph(self.root)
        graph.buffer("rgb", 16)
        self.path.write_bytes(self.raw + b"\n")
        with self.assertRaisesRegex(ValueError, "k/"):
            graph.op(self.op.split())
        with self.assertRaisesRegex(ValueError, "weights"):
            pack.checked("weights.f16", self.path)

    def test_trial_build_is_unofficial_and_cannot_replace_a_file(self):
        dst = self.root / pack.NAME
        files = {"weights.f16": b"demo"}
        pack.write(dst, files, official=False)
        with zipfile.ZipFile(dst) as z:
            self.assertEqual(z.read("weights.f16"), b"demo")
            index = json.loads(z.read("files.json"))
            self.assertEqual(index, {"official": False, "files": {"weights.f16": "2a97516c354b6884"}})
        with self.assertRaises(FileExistsError):
            pack.write(dst, files, official=False)


if __name__ == "__main__":
    unittest.main()
