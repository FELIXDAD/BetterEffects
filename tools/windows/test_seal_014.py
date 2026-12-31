"""Headless tests of the walk itself. Never launch BAE or send input."""
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import seal_014 as walk
from seal_queue import chunk, insert, rows, u32


class TestSeal(unittest.TestCase):
    def setUp(self):
        # The platform is cached when seal_014 is imported, before the simulated run.
        platform = mock.patch.object(walk, "PLATFORM", "win")
        platform.start()
        self.addCleanup(platform.stop)

    def test_one_failure_does_not_skip_the_next_case(self):
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            command = ["seal", __file__, str(folder), "--only", "icons", "expand", "svg", "gif", "webp"]
            with mock.patch.object(walk.sys, "argv", command), mock.patch.object(walk.sys, "platform", "win32"), \
                    mock.patch.dict(walk.os.environ, GITHUB_ACTIONS="true"), \
                    mock.patch.object(walk, "run_step", side_effect=[RuntimeError("test fault")] + [("通过", "ok")] * 4):
                self.assertTrue(walk.main())
            table = (folder / "result.md").read_text(encoding="utf-8")
            self.assertIn("test fault", table)
            self.assertEqual(table.count("|通过|"), 4)
            self.assertIn("WebP", table)

    def test_only_a_trial_can_defer_unmerged_work(self):
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            command = ["seal", __file__, str(folder), "--group", "1", "--trial"]
            with mock.patch.object(walk.sys, "argv", command), mock.patch.object(walk.sys, "platform", "win32"), \
                    mock.patch.dict(walk.os.environ, GITHUB_ACTIONS="true"), \
                    mock.patch.object(walk.subprocess, "check_output", return_value="train: test (#3274: accepted)"), \
                    mock.patch.object(walk, "run_step", return_value=("通过", "read")) as run:
                self.assertFalse(walk.main())
                self.assertEqual(run.call_count, 1)
            self.assertEqual((folder / "result.md").read_text(encoding="utf-8").count("|待收|"), 9)

    def test_both_motion_paths_are_required_on_both_platforms(self):
        for system in ("mac", "win"):
            with tempfile.TemporaryDirectory() as work, mock.patch.object(walk, "PLATFORM", system), \
                    mock.patch.object(walk.sys, "platform", "darwin" if system == "mac" else "win32"), \
                    mock.patch.dict(walk.os.environ, GITHUB_ACTIONS="true"), \
                    mock.patch.object(walk.sys, "argv", ["seal", __file__, work, "--only", "position", "anchor"]), \
                    mock.patch.object(walk, "run_step", return_value=("通过", "read")) as run:
                self.assertFalse(walk.main())
                self.assertEqual([call.args[2] for call in run.call_args_list], ["position", "anchor"])
                self.assertEqual((Path(work) / "result.md").read_text(encoding="utf-8").count("|通过|"), 2)

    def test_synthetic_queue_must_reference_the_surviving_compositions(self):
        with tempfile.TemporaryDirectory() as work:
            file = Path(work) / "Queue.aep"
            data = b"Egg!" + chunk(b"LIST", b"LRdr")
            for key in (13, 25):
                data += chunk(b"idta", b"\0\4" + bytes(14) + u32(key))
            file.write_bytes(chunk(b"RIFX", data))
            insert(file)
            self.assertEqual(rows(file), [13, 25])
            file.write_bytes(file.read_bytes()[:-28])
            with self.assertRaises(AssertionError):
                rows(file)

    def test_final_table_requires_both_platforms_and_every_pair_of_pictures(self):
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            for system in ("win", "mac"):
                for number, (case, _, _, title) in enumerate(walk.STEPS, 1):
                    path = folder / system / case
                    path.mkdir(parents=True)
                    state = (
                        "不适用" if system == "mac" and case in walk.MAC_GAPS else "通过")
                    walk.record(path / "step.json", rev="fake", platform=system, number=number, title=title,
                                state=state, seconds=3, detail="fixture")
                    for name in ("before.png", "after.png", "readback.json"):
                        (path / name).touch()
                        if system == "win" and case in walk.BILINGUAL:
                            (path / ("zh-" + name)).touch()
            self.assertEqual(walk.report(folder, True), 0)
            table = (folder / "result.md").read_text(encoding="utf-8")
            for system in ("mac", "win"):
                self.assertIn(f"|{system}|11|分离位置路径拖动|通过|", table)
                self.assertIn(f"|{system}|12|锚点路径拖动|通过|", table)
            evidence = folder / "mac" / "anchor" / "readback.json"
            evidence.unlink()
            self.assertEqual(walk.report(folder, True), 1)
            evidence.touch()
            (folder / "win" / "icons" / "before.png").unlink()
            (folder / "mac" / "expand" / "step.json").unlink()
            self.assertEqual(walk.report(folder, True), 2)

    def test_chinese_menu_accepts_windows_mnemonics_and_shortcuts(self):
        import re
        import sys
        modules = {name: mock.Mock() for name in ("PIL", "bae_window", "plugin_market", "press_keys")}
        with mock.patch.dict(sys.modules, modules), mock.patch.object(sys, "platform", "win32"):
            import seal_ui
            desk = mock.Mock(zh=True)
            desk.d.menus.return_value = [1]
            desk.d.inside.return_value = [("清除\tDel", 20, 200, 80, 222), ("混合模式(B)", 30, 230, 90, 252)]
            with mock.patch.object(seal_ui.time, "sleep"):
                seal_ui.Desktop.menu(desk, "编辑", "清除")
                desk.click.assert_called_once_with((50, 211))
                pattern = desk.d.middle.call_args.args[0]
                self.assertRegex("编辑(E)", pattern)
                self.assertRegex("编辑", pattern)
                self.assertIsNone(re.search(pattern, "编辑器(E)"))
                seal_ui.Desktop.menu(desk, "图层", "混合模式")
                desk.click.assert_called_with((60, 241))

    def test_both_languages_run_even_if_the_first_fails(self):
        with mock.patch.object(walk, "PLATFORM", "win"), \
                mock.patch.object(walk, "run_language", side_effect=[RuntimeError("en fault"), ("通过", "seen")]) as run:
            state, message = walk.run_step(None, None, "clear", 300)
            self.assertEqual([call.args[-1] for call in run.call_args_list], ["en", "zh"])
            self.assertEqual(state, "失败")
            self.assertIn("zh 通过", message)

    def test_coverage(self):
        import ast
        tree = ast.parse(Path(__file__).with_name("seal_cases.py").read_text(encoding="utf-8"))
        methods = {n.name for n in ast.walk(tree) if isinstance(n, ast.FunctionDef)}
        self.assertEqual(len(walk.STEPS), 24)
        self.assertTrue({row[0] for row in walk.STEPS} <= methods)
        self.assertEqual(sorted(set(row[1] for row in walk.STEPS)), [1, 2, 3])


if __name__ == "__main__":
    unittest.main()
