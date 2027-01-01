"""Static release checks using only synthetic zip files and a mock CLI."""
import io
import json
from pathlib import Path
from types import SimpleNamespace
import sys
import tempfile
import unittest
from unittest import mock
import zipfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import review_updates as review

NAME = "org.example.example"
OLD = {"version": "1.0.0"}
NEW = {"version": "1.1.0", "package": {"url": "https://github.com/org/example/releases/download/v1.1/a.baeplugin"},
       "level": "content", "fingerprint": "new"}
ENTRY = {"id": NAME, "versions": [OLD], "follow": "org/example"}


def archive(text):
    data = io.BytesIO()
    with zipfile.ZipFile(data, "w") as out:
        out.writestr("main.js", text)
        out.writestr("icon", b"\x00")
    return data.getvalue()


class Review(unittest.TestCase):
    def test_existing_pending_release_is_reviewed_and_signed_versions_are_skipped(self):
        old = {NAME: ENTRY}
        served = {NAME: {**ENTRY, "versions": [NEW, OLD]}}
        self.assertEqual(list(review.candidates(old, served, served, {})), [])
        self.assertEqual(list(review.candidates(old, old, old, {NAME: NEW})), [(NAME, NEW, True)])
        self.assertEqual(list(review.candidates(old, served, old, {})), [(NAME, NEW, False)])

    def test_only_the_listed_repository_and_the_exact_asset_are_accepted(self):
        with mock.patch.object(review.subprocess, "check_output", return_value=b"other") as download:
            with self.assertRaises(ValueError):
                review.package("someone/else", NEW)
            download.assert_not_called()
            version = {**NEW, "package": {**NEW["package"], "size": 5, "sha256": "wrong"}}
            with self.assertRaises(ValueError):
                review.package("org/example", version)

    def test_local_recheck_rejects_a_different_permission_set(self):
        version = {**NEW, "permissions": ["project:write"]}
        result = {"entry": {**ENTRY, "versions": [version]}}
        with mock.patch.object(review.follow.checks, "run", return_value=(0, result)) as run:
            with self.assertRaises(ValueError):
                review.check("bae", ENTRY, NEW, b"x")
            self.assertEqual(run.call_args.args[2], "release-entry")

    def test_data_prints_a_command_and_code_only_writes_a_diff(self):
        for pending in (False, True):
            with self.subTest(pending=pending), tempfile.TemporaryDirectory() as work:
                opts = SimpleNamespace(bae=Path("bae"), xtask=Path("xtask"), out=Path(work))
                signed = {"plugins": [ENTRY]}
                responses = ["there is something to publish", "\n" * 7 + json.dumps(signed),
                             json.dumps({NAME: NEW} if pending else {}), "{}"]
                served = {NAME: ENTRY if pending else {**ENTRY, "versions": [NEW, OLD]}}
                with mock.patch.object(review, "run", side_effect=responses) as commands, \
                     mock.patch.object(review, "snapshots", return_value=("dev", "live")), \
                     mock.patch.object(review, "entries", side_effect=[{NAME: ENTRY}, served]), \
                     mock.patch.object(review, "check", return_value=(pending, False)), \
                     mock.patch.object(review, "package", side_effect=[archive("new\n"), archive("old\n")]):
                    self.assertEqual(review.review(opts, 1), 0)
                    self.assertIn("--look", commands.call_args_list[0].args)
                    self.assertEqual(commands.call_count, 4)
                folder = opts.out / "1"
                text = (folder / "review.txt").read_text()
                self.assertEqual("--publish" in text, not pending)
                if pending:
                    diff = (folder / f"{NAME}-1.1.0.diff").read_text()
                    self.assertIn("-old\n+new", diff)
                    self.assertNotIn("icon", diff)
