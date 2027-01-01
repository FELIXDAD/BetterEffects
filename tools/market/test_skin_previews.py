"""Focused fixtures for the skin review job. No third-party packages."""
import hashlib
import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import skin_previews as preview  # noqa: E402


class SkinPreview(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.home = Path(tmp.name)
        self.out = self.home / "captures"
        reviewer = patch.object(preview, "review")
        self.review = reviewer.start()
        self.addCleanup(reviewer.stop)
        root = self.home / "plugins" / "org.test.night" / "1.0.0"
        root.mkdir(parents=True)
        (root / "bae-plugin.toml").write_text('[[skin]]\nid="night"\n[[skin]]\nid="day"\n')
        self.info = dict(id="org.test.night", version="1.0.0", level="content", fingerprint="a" * 64)
        self.entry = dict(kind="skin", cover="submitted.jpg", screenshots=["fake.jpg"])

    @patch.object(preview, "screenshot")
    def test_denied_package_never_reaches_a_renderer_or_a_receipt(self, render):
        self.review.side_effect = ValueError("invalid icon")
        with self.assertRaisesRegex(ValueError, "invalid icon"):
            preview.generate("bae", self.home, self.entry, self.info, self.out)
        self.review.assert_called_once_with(self.home / "plugins" / self.info["id"] / self.info["version"])
        render.assert_not_called()
        self.assertFalse(self.out.exists())

    @patch.object(preview.subprocess, "run", side_effect=TimeoutError)
    def test_fixed_clock_and_demo_for_the_requested_skin(self, spawn):
        key = "market:org.test.night/day"
        with self.assertRaises(TimeoutError):
            preview.screenshot("bae", self.home, key, self.home)
        args, kwargs = spawn.call_args
        self.assertEqual(args[0], ["bae", "--headless", "--smoke-test", "30"])
        env = kwargs["env"]
        self.assertEqual(env["BAE_SMOKE_SKIN"], key)
        self.assertEqual(env["BAE_SMOKE_FIXED_TIME"], "1")
        self.assertEqual(env["BAE_SMOKE_DEMO"], "1")
        self.assertEqual(env["BAE_SMOKE_SIZE"], "1280x720")
        self.assertEqual(env["BAE_LANG"], "zh")

    @patch.object(preview, "screenshot", side_effect=[b"night", b"day"])
    def test_only_host_images_are_listed(self, render):
        preview.generate("bae", self.home, self.entry, self.info, self.out)
        self.assertEqual([call.args[2] for call in render.call_args_list],
                         ["market:org.test.night/night", "market:org.test.night/day"])
        receipt = json.loads(next(self.out.glob("*.json")).read_text())
        self.assertEqual(receipt["fingerprint"], "a" * 64)
        self.assertEqual([img["sha256"] for img in receipt["images"]],
                         [hashlib.sha256(data).hexdigest() for data in [b"night", b"day"]])
        self.assertNotIn("submitted", str(receipt))

    @patch.object(preview, "screenshot")
    def test_motion_uses_only_the_reviewers_static_composite(self, render):
        def draw(root, *extra):
            if extra:
                key, frame = extra
                frame.write_bytes(b"\xff\xd8" + key.encode() + b"\xff\xd9")

        self.review.side_effect = draw
        preview.generate("bae", self.home, dict(self.entry, shelves=["skin/motion"]), self.info, self.out)
        self.assertEqual([call.args[2] for call in render.call_args_list], ["adobe", "adobe"])
        self.assertEqual({p.read_bytes() for p in self.out.glob("*.jpg")},
                         {b"\xff\xd8night\xff\xd9", b"\xff\xd8day\xff\xd9"})

    @patch.object(preview, "screenshot")
    def test_no_capture_for_code_or_an_unlisted_skin(self, render):
        for entry, info in [(self.entry, dict(self.info, level="script")),
                            (self.entry, dict(self.info, asks=[{"key": "project:write"}])),
                            (dict(kind="preset"), self.info)]:
            with self.assertRaises(ValueError):
                preview.generate("bae", self.home, entry, info, self.out)
        render.assert_not_called()

    @patch.object(preview, "screenshot", side_effect=[b"night", TimeoutError()])
    def test_missing_frame_does_not_authorize_publication(self, render):
        with self.assertRaises(TimeoutError):
            preview.generate("bae", self.home, self.entry, self.info, self.out)
        self.assertFalse(list(self.out.glob("*.json")))
