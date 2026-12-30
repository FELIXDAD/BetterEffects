"""Tests for mac_crashes.py: `python3 -m unittest discover -s tools/ci`."""

import contextlib
import io
import json
import os
import pathlib
import tempfile
import unittest

from mac_crashes import collect, records, without_names

RECORD = {
    "procName": "bae_media-1", "procPath": "/Users/somebody/work/bae_media-1", "crashReporterKey": "WHICH-COMPUTER", "userID": 501,
    "osVersion": {"train": "macOS 26.7", "build": "25G342"},
    "exception": {"type": "EXC_BREAKPOINT", "signal": "SIGTRAP"}, "termination": {"indicator": "Trace/BPT trap: 5"},
    "faultingThread": 1, "asi": {"libdispatch.dylib": ["BUG IN CLIENT OF LIBDISPATCH: Semaphore object deallocated while in use"]},
    "usedImages": [{"name": "bae_media-1"}, {"name": "libdispatch.dylib"}],
    "threads": [
        {"frames": [{"imageIndex": 0, "imageOffset": 4096}]},
        {"name": "bae-decoder", "queue": "q", "triggered": True,
         "frames": [{"imageIndex": 1, "symbol": "_dispatch_semaphore_dispose", "symbolLocation": 12},
                    {"imageIndex": 0, "symbol": "end", "symbolLocation": 4, "sourceFile": "mod.rs", "sourceLine": 7}]},
    ],
}


class Crashes(unittest.TestCase):
    def test_what_ended_the_program_is_told_without_whose_it_is(self):
        with tempfile.TemporaryDirectory() as folder:
            place, to = pathlib.Path(folder, "reports"), pathlib.Path(folder, "out")
            place.mkdir()
            (place / "old.ips").write_text("{}\n{}")
            os.utime(place / "old.ips", (1, 1))
            (place / "bae_media.ips").write_text('{"app_name":"bae_media-1"}\n' + json.dumps(RECORD).replace("/", "\\/"))
            printed = io.StringIO()
            with contextlib.redirect_stdout(printed):
                self.assertEqual(collect(to, 2, 0, [place, pathlib.Path(folder, "none")]), 1)
            said = printed.getvalue()
            for part in ("SIGTRAP", "macOS 26.7", "thread 1 (this one) bae-decoder q", "BUG IN CLIENT OF LIBDISPATCH",
                         "_dispatch_semaphore_dispose + 12", "end + 4 (mod.rs:7)", "+0x1000", "1 crash records"):
                self.assertIn(part, said)
            kept = (to / "bae_media.ips").read_text() + (to / "bae_media.txt").read_text()
            self.assertIn("/Users/someone/work", kept)
            for whose in ("somebody", "WHICH-COMPUTER", "userID"):
                self.assertNotIn(whose, kept)

    def test_none_and_one_that_cannot_be_read(self):
        with tempfile.TemporaryDirectory() as folder:
            place, to = pathlib.Path(folder), pathlib.Path(folder, "out")
            with contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(collect(to, 0, 0, [place]), 0)
                self.assertFalse(to.exists())
                (place / "half.ips").write_text('{"app_name":"a"}\n{"threads": [')
                self.assertEqual(collect(to, 0, 0, [place]), 1)
            self.assertIn("half", (to / "half.txt").read_text())
            self.assertEqual(records(9e12, [place]), [])

    def test_names_go_out_of_paths(self):
        self.assertEqual(without_names("/Users/me/x \\/Users\\/me\\/y /Users/Shared/z"), "/Users/someone/x \\/Users\\/someone\\/y /Users/Shared/z")


if __name__ == "__main__":
    unittest.main()
