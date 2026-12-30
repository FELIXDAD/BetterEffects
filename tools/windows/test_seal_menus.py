"""Headless tests of the Windows menu audit, including negative evidence."""
import json
from pathlib import Path
import tempfile
import unittest

from seal_menus import Row, ROOTS, DISPLAYS, Evidence, arrow, check_folder, name, report, submenus, targets


class Menus(unittest.TestCase):
    def test_all_enabled_submenus_and_both_ends(self):
        rows = [Row(i, str(i), i not in (0, 4, 8), i if i in (2, 4, 5) else 0) for i in range(9)]
        self.assertEqual([r.index for r in targets(rows)], [1, 2, 5, 7])
        self.assertEqual(targets(rows[:1]), [])
        self.assertEqual(targets(rows[:2]), rows[1:2])

    def test_drawn_branches_have_an_arrow_even_if_the_title_is_ambiguous(self):
        rows = [Row(50000, title, True) for title in
                ("File...", "Audio", "Effect", "Transform", "Effect ›", "Transform ›", "Variable Font Axes ›")]
        rows.append(Row(50000, "Disabled ›", False))
        self.assertEqual([r.title for r in submenus(rows)], ["Effect ›", "Transform ›", "Variable Font Axes ›"])

    def test_scroll_arrow_is_in_the_gutter(self):
        for frame, dpi, tip in [((32, 9, 368, 768), 96, (58, 757)),
                                ((48, 11, 532, 1080), 144, (89, 1064))]:
            x, y = arrow(frame, dpi, False)
            self.assertLessEqual(abs(x-tip[0]), 3)
            self.assertLessEqual(abs(y-tip[1]), 2)
            self.assertLess(arrow(frame, dpi, True)[1], frame[1] + 20)

    def test_missing_picture_and_unvisited_root(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp)
            Evidence(out).write(["File"], "open")
            self.assertIn("Window", check_folder(out, "bar")[1])
            self.assertIn("before.png", check_folder(out, "bar")[1])
            row = dict(path=["Layer"], ok=True, detail="opened", image="lost.png")
            (out / "menus.jsonl").write_text(json.dumps(row))
            self.assertIn("lost.png", check_folder(out, "bar")[1])

    def test_unlit_leaf_does_not_skip_other_displays(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp)
            self.assertEqual(report(out, ROOTS), 1)
            for lane, roots in ROOTS.items():
                for screen in DISPLAYS:
                    folder = out / (lane+"-"+name(screen))
                    folder.mkdir()
                    (folder / "before.png").touch()
                    log = Evidence(folder)
                    for key in ["Start", *roots, "End"]:
                        log.write([key, "nested", "last"], "hot")
            self.assertEqual(report(out, ROOTS), 0)
            folder = out / ("bar-"+name(DISPLAYS[0]))
            Evidence(folder).write(["Layer", "New", "Tail"], "lit wrong item", False)
            self.assertEqual(report(out, ROOTS), 1)
            self.assertIn("Layer / New / Tail", (folder / "lines.md").read_text())
            self.assertTrue((out / ("popup-"+name(DISPLAYS[-1])) / "lines.md").exists())


if __name__ == "__main__":
    unittest.main()
