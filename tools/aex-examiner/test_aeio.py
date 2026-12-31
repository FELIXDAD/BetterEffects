"""The import examiner has to be loaded at startup, before a file is opened."""
import pathlib
import tempfile
import unittest
from unittest.mock import patch

import run


class Reader(unittest.TestCase):
    def test_import_kit(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(run.sys, "platform", "linux"):
            root = pathlib.Path(tmp)
            library = root / "reader.dylib"
            library.write_bytes(b"test")
            run.pack_reader(library, root / "kit")
            bundle = root / "kit/plug-ins/BAE Three.plugin/Contents"
            resource = (bundle / "Resources/BAE Three.rsrc").read_bytes()
            self.assertIn(b"AEgx", resource)
            self.assertIn(b"\x0bGeneralMain", resource)
            self.assertNotIn(b"EffectMain", resource)
            self.assertEqual((bundle / "MacOS/BAE Three").read_bytes(), b"test")
            self.assertEqual((root / "kit/three.b3f").read_bytes(),
                             b"BAE3\xff\0\0\x80\0\xff\0\x40\0\0\xff\xc0")
            self.assertIn("0, 2, 1", (root / "kit/reader.jsx").read_text())
            self.assertIn(b"eFKT", run.resources())
            self.assertIn(b"EffectMain", run.resources())
