"""Headless regressions for seal_dialogs. Never change the display."""
from contextlib import redirect_stdout
import io
import json
from pathlib import Path
import sys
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

    # 384h, 1024 x 768. The second row extends six points below the window.
    footer = {("Cancel", 682, 662, 744, 686), ("OK", 752, 662, 805, 686)}
    original = footer | {("Format Options...", 623, 259, 742, 283),
                         ("Format Options...", 643, 689, 762, 713)}
    revealed = footer | {("Format Options...", 623, 179, 742, 203),
                         ("Format Options...", 643, 609, 762, 633)}

    def test_scrolling_must_reveal_both_rows_without_moving_decisions(self):
        scroll = mock.Mock()
        evidence = mock.Mock()
        read = mock.Mock(side_effect=[self.original, self.revealed])
        rows, audio = dialogs.reveal_formats(self.work, read, scroll, evidence)
        evidence.assert_called_once_with(sorted(self.original))
        scroll.assert_called_once_with()
        self.assertEqual(rows, sorted(self.revealed))
        self.assertEqual(audio, ("Format Options...", 643, 609, 762, 633))
        with self.assertRaisesRegex(AssertionError, "footer moved"):
            moved = self.revealed - self.footer | {self.ok, self.cancel}
            dialogs.reveal_formats(self.work, mock.Mock(side_effect=[self.original, moved]), scroll, evidence)

    def test_still_clipped_and_covered_by_footer_are_both_failures(self):
        for bottom in (713, 670, 657):
            rows = self.footer | {("Format Options...", 623, 259, 742, 283),
                                  ("Format Options...", 643, bottom-24, 762, bottom)}
            with self.subTest(bottom=bottom), self.assertRaisesRegex(AssertionError, "cannot reveal"):
                dialogs.reveal_formats(self.work, lambda: rows, mock.Mock(), mock.Mock())

    def test_wav_click_uses_new_coordinates_and_excludes_the_parent(self):
        child = {("Cancel", 604, 662, 666, 686), ("OK", 674, 662, 727, 686)}
        current = self.original

        def scroll(*args):
            nonlocal current
            current = self.revealed

        def click(point):
            nonlocal current
            self.assertEqual(point, (702, 621))
            current = current | child

        with tempfile.TemporaryDirectory() as tmp, mock.patch.dict(sys.modules, {"seal_ui": mock.Mock()}), \
                mock.patch.object(dialogs, "wheel", scroll), mock.patch.object(dialogs.time, "sleep"), \
                mock.patch.object(dialogs, "capture", lambda path: path.write_bytes(bytes(1024))), \
                mock.patch.object(dialogs, "buttons", lambda *_: current.copy()):
            walk = mock.Mock(out=Path(tmp), click=click)
            dialogs.Survey(walk, self.work).check("Format Options / WAV", prepare=set,
                                                  required=("OK", "Cancel"), audio=True)
            row = json.loads((walk.out / "dialogs.jsonl").read_text(encoding="utf-8"))
            self.assertTrue(row["ok"], row)
            self.assertEqual(set(map(tuple, row["buttons"])), child)
            self.assertEqual(set(map(tuple, row["parent_buttons"])), self.revealed)
            self.assertTrue((walk.out / "01-unscrolled.png").exists())

    def test_tiff_selection_itself_is_the_action(self):
        walk = mock.Mock()
        walk.find.side_effect = lambda text: "TIFF" not in text
        survey = dialogs.Survey(walk, self.work)

        def inspect(title, *args, **kwargs):
            if title != "Format Options / TIFF Sequence":
                return
            action, prepare, _ = args
            prepare()
            self.assertEqual(walk.tap.call_count, 1)
            action()
            self.assertIn("TIFF", walk.tap.call_args.args[0])

        with mock.patch.object(survey, "check", side_effect=inspect), mock.patch.object(dialogs, "MAC", False):
            survey.visit()
        self.assertEqual(walk.tap.call_count, 3)

    def test_picker_does_not_ignore_unnamed_buttons(self):
        with mock.patch.object(dialogs, "MAC", True), mock.patch.object(dialogs, "ax") as ax:
            ax.return_value = [self.cancel, ("Open", 857, 548, 933, 574), ("(button)", 1020, 40, 1030, 60)]
            with self.assertRaisesRegex(AssertionError, "outside"):
                dialogs.verify(self.work, dialogs.buttons(None, True), ("Cancel", "Open"))
            ax.assert_called_once_with(None, "picker-buttons")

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
