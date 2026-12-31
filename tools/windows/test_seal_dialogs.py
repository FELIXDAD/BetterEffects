"""Headless regressions for seal_dialogs. Never change the display."""
from contextlib import redirect_stdout
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest import mock

import seal_dialogs as dialogs


class TestBounds(unittest.TestCase):
    work = (0, 30, 1024, 707)
    ok = ("OK", 744, 654, 808, 680)
    cancel = ("Cancel", 632, 654, 738, 680)

    def test_dock_can_cover_only_the_bottom_part(self):
        with self.assertRaisesRegex(AssertionError, "outside.*OK.*724"):
            dialogs.verify(self.work, [self.cancel, ("OK", 750, 700, 810, 724)])

    def test_each_edge_and_each_button(self):
        dialogs.verify(self.work, [self.ok, self.cancel, ("Extra", *self.work)])
        for box in [(-1, 50, 20, 70), (2, 29, 22, 80), (900, 30, 1025, 80),
                    (2, 680, 82, 708), (2, 30, 2, 40)]:
            with self.subTest(box=box), self.assertRaisesRegex(AssertionError, "Extra"):
                dialogs.verify(self.work, [self.ok, self.cancel, ("Extra", *box)])

    def test_missing_action_or_empty_tree_is_not_success(self):
        with self.assertRaisesRegex(AssertionError, "missing.*OK"):
            dialogs.verify(self.work, [self.cancel], ("Cancel", "OK"))
        with self.assertRaisesRegex(AssertionError, "no decision"):
            dialogs.verify(self.work, [("Format Options...", 12, 34, 56, 78)])

    def test_actual_survey_matches_the_expected_inventory(self):
        survey = dialogs.Survey(None, self.work)
        with mock.patch.object(survey, "check") as check:
            survey.visit()
        names = [call.args[0] for call in check.call_args_list]
        self.assertEqual(names, dialogs.inventory())
        self.assertEqual(len(names), len(set(names)))
        print("Dialogs per display", len(names))

    def test_report_requires_both_windows_resolutions_and_every_entry(self):
        with tempfile.TemporaryDirectory() as tmp, mock.patch.object(dialogs, "MAC", False), redirect_stdout(io.StringIO()):
            root = Path(tmp)
            for display in dialogs.SIZES:
                path = root / ("%dx%d-%d" % display)
                path.mkdir()
                log = path / "dialogs.jsonl"
                data = [json.dumps({"name": name, "work": self.work, "buttons": [self.ok],
                                    "prefix": str(i), "ok": True}) for i, name in enumerate(dialogs.inventory())]
                log.write_text("\n".join(data), encoding="utf-8")
                if display == dialogs.SIZES[0]:
                    self.assertEqual(dialogs.report(root), 1)
            self.assertEqual(dialogs.report(root), 0)
            log.write_text("\n".join(data[1:]), encoding="utf-8")
            self.assertEqual(dialogs.report(root), 1)


if __name__ == "__main__":
    unittest.main()
