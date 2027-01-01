"""python3 -m unittest tools/market/test_follow.py: what follow.py does with what GitHub and the checks say."""
import base64
import json
import sys
import tempfile
import unittest
import zipfile
from argparse import Namespace
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check as checks  # noqa: E402
import follow  # noqa: E402
import kinds  # noqa: E402


def version(number, **more):
    return {"version": number, "level": "content", "package": {"url": number}, **more}


def entry(name, *versions, **more):
    return {"id": name, "follow": "someone/glow", "kind": "effect", "license": "MIT", "name": {"en": name},
            "category": "color", "summary": {"en": "words"}, "versions": list(versions), **more}


class Follow(unittest.TestCase):
    def setUp(self):
        self.folder = tempfile.TemporaryDirectory()
        self.root = Path(self.folder.name)
        self.addCleanup(self.folder.cleanup)
        self.options = Namespace(market=self.root / "market", served=self.root / "served", out=self.root / "new.json",
                                 new=self.root / "new.json", issue=self.root / "issue.md",
                                 results=[self.root / "mac", self.root / "win"])
        self.list("com.a.glow")

    def list(self, name):
        for folder in (self.options.market, self.options.served):
            follow.write_json(folder / "entries" / f"{name}.json", entry(name, version("1.0.0")))

    def look(self, end, note=None):
        """GitHub leads to `end`, and the release has `note` (None: nothing)."""
        def curl(url, *more):
            return end if url.endswith("/latest") else note and json.dumps(note)
        with mock.patch.object(follow, "curl", curl):
            follow.look(self.options)
        found = follow.read(self.options.out, {})
        follow.write_json(self.options.served / "state.json", found["state"])
        return found["new"], found["state"]["com.a.glow"]

    def test_no_follow_is_an_explicit_choice_for_a_new_github_release(self):
        repo = "https://github.com/someone/glow"
        release = version("1.0.0", package={"url": repo + "/releases/download/v1/glow.baeplugin", "sha256": "abc"})
        plugin = entry("com.a.glow", release, repository=repo, author={"name": "A"}, cover={"url": "cover.jpg"})

        def review(item, before=None):
            f = checks.Findings()
            checks.says(item, item["id"], [], before, f)
            self.assertFalse(f.wrong)
            return any("--no-follow" in reason for reason in f.look)

        self.assertFalse(review(plugin))
        plugin.pop("follow")
        self.assertTrue(review(plugin))
        self.assertFalse(review(plugin, plugin))
        release["package"]["url"] = "packages/glow.baeplugin"
        self.assertFalse(review(plugin))

    def test_a_new_release_is_found_once(self):
        end = "https://github.com/someone/glow/releases/tag/v1.1.0"
        note = {"id": "com.a.glow", "version": "1.1.0", "package": {"url": "com.a.glow-1.1.0.baeplugin"}}
        new, _ = self.look(end, note)
        self.assertEqual(new[0]["url"],
                         "https://github.com/someone/glow/releases/download/v1.1.0/com.a.glow-1.1.0.baeplugin")
        new, state = self.look(end, {**note, "version": "1.0.0"})
        self.assertEqual((new, state["done"]), ([], "v1.1.0"))

    def test_what_is_wrong_is_tried_three_times(self):
        for end, note, why in (
            (None, None, "不公开"),
            ("https://github.com/someone/glow/releases", None, "Release"),
            ("https://github.com/other/glow/releases/tag/v2", None, "other/glow"),
            ("https://github.com/someone/glow/releases/tag/v3", None, "bae-plugin.json"),
            ("https://github.com/someone/glow/releases/tag/v4", {"id": "com.b"}, "com.b"),
        ):
            new, state = self.look(end, note)
            self.assertEqual(new, [])
            self.assertIn(why, state["why"])
        end = "https://github.com/someone/glow/releases/tag/v5"
        for _ in range(5):
            _, state = self.look(end)
        self.assertEqual(state["failed"], 3)
        follow.write_json(self.options.new, {"new": [], "state": {"com.a.glow": state}})
        follow.write(self.options)
        self.assertIn("`v5`", self.options.issue.read_text("utf-8"))
        # The repository was away and is back: nothing else is wrong with it.
        for _ in range(4):
            _, state = self.look(None)
        self.assertEqual((state["failed"], state["tag"]), (3, None))
        # The next one is another chance.
        _, state = self.look("https://github.com/someone/glow/releases/tag/v6")
        self.assertEqual(state["failed"], 1)

    def results(self, *results):
        one = {"id": "com.a.glow", "tag": "v1.1.0", "version": "1.1.0", "url": "u"}
        follow.write_json(self.options.new, {"new": [one], "state": {"com.a.glow": {"tag": "v1.1.0"}}})
        for folder, more in zip(self.options.results, results):
            if more is not None:
                follow.write_json(folder / "com.a.glow.json", {"id": "com.a.glow", "version": "1.1.0", **more})
        follow.write(self.options)
        served = self.options.served
        return (follow.entries(served)["com.a.glow"], follow.read(served / "waiting.json", None),
                follow.read(served / "state.json", {})["com.a.glow"])

    def test_what_passes_everywhere_is_put_there(self):
        new = entry("com.a.glow", version("1.1.0", review="machine"), version("1.0.0"), summary={"en": "new words"})
        old = self.options.served / "entries/com.a.glow.json"
        follow.write_json(old, {**follow.read(old, {}), "about": {"en": "not said any more"}})
        good = {"wrong": [], "entry": new, "code": False,
                "pictures": {"pictures/com.a.glow-12345678.png": base64.b64encode(b"a picture").decode()}}
        there, waiting, state = self.results(good, good)
        self.assertEqual([v["version"] for v in there["versions"]], ["1.1.0", "1.0.0"])
        self.assertEqual((there["summary"]["en"], waiting, state["done"]), ("new words", {}, "v1.1.0"))
        self.assertNotIn("about", there)
        self.assertTrue((self.options.served / "pictures/com.a.glow-12345678.png").is_file())
        bad = {**good, "pictures": {"pictures/../../x.png": ""}}
        with self.assertRaises(ValueError):
            self.results(bad, bad)

    def test_one_system_is_not_enough(self):
        good = {"wrong": [], "entry": entry("com.a.glow", version("1.1.0")), "pictures": {}}
        for other in (None, {"wrong": ["it hangs"]}):
            there, _, state = self.results(good, other)
            self.assertEqual((len(there["versions"]), state["failed"]), (1, 1))

    def test_followed_skins_wait_for_the_review_job_without_copying_author_images(self):
        plugin = "com.a.glow"
        url = "https://github.com/someone/glow/releases/download/v1.1.0/skin.baeplugin"
        current = version("1.1.0", package={"url": url, "sha256": "a" * 64})
        previous = version("1.0.0", package={"url": "old.baeplugin", "sha256": "b" * 64})
        old = entry(plugin, previous, kind="skin", author={"name": "Example"},
                    repository="https://github.com/someone/glow", cover={"url": "pictures/old.jpg"})
        for folder in (self.options.market, self.options.served):
            follow.write_json(folder / "entries" / f"{plugin}.json", old)
        candidate = dict(old, versions=[current, *old["versions"]], cover={"url": "pictures/author.jpg"})
        one = dict(id=plugin, version="1.1.0", url=url)
        self.options.bae = "bae"
        self.options.out = self.root / "followed"
        with mock.patch.object(checks, "fetch"), mock.patch.object(checks, "package") as install, \
                mock.patch.object(checks, "run", return_value=(0, {"entry": candidate})):
            follow.check_one(self.options, one)
        install.assert_not_called()
        report = follow.read(self.options.out / f"{plugin}.json", {})
        self.assertFalse(report["wrong"])
        self.assertNotIn("pictures", report)
        there, waiting, state = self.results(report, report)
        self.assertEqual((there, waiting, state["failed"]), (old, {plugin: current}, 0))
        self.assertNotIn("review", waiting[plugin])

    def test_what_carries_code_or_is_called_otherwise_waits_for_a_person(self):
        for more in ({"code": True}, {"changed": ["license"]}):
            new = {"wrong": [], "entry": entry("com.a.glow", version("1.1.0")), "pictures": {}, **more}
            there, waiting, _ = self.results(new, new)
            self.assertEqual((len(there["versions"]), waiting["com.a.glow"]["version"]), (1, "1.1.0"))
        # Somebody read it and merged it.
        follow.write_json(self.options.market / "entries/com.a.glow.json", entry("com.a.glow", version("1.1.0")))
        follow.write_json(self.options.new, {"new": [], "state": {}})
        follow.write(self.options)
        self.assertEqual(follow.read(self.options.served / "waiting.json", None), {})

    def test_an_id_is_its_own_in_an_aep_file(self):
        def wrong(name, others, **more):
            f, cover = checks.Findings(), {"url": "pictures/a.jpg"}
            one = {**entry(name, version("1.0.0"), author={"name": "A"}, cover=cover), "follow": None, **more}
            checks.says(one, name, [entry(o, version("1.0.0")) for o in others], None, f)
            return [w for w in f.wrong if "31" in w or "org.bae" in w]
        first = "io.github.somebody-long.plug-in"
        self.assertEqual(len(first), 31)
        self.assertEqual(len(wrong(first + "-one", [first + "-two"])), 1)
        self.assertEqual(wrong(first[:-1], [first + "-two"]), [])
        self.assertEqual(len(wrong("org.bae.mine", [], repository="https://github.com/a/b")), 1)
        ours = "https://github.com/FELIXDAD/BetterEffects/tree/dev/plugins/market/dots"
        self.assertEqual(wrong("org.bae.dots", [], repository=ours), [])

    def test_the_places_are_those_of_the_page_authors_read(self):
        file = json.loads(kinds.FILE.read_text("utf-8"))
        self.assertEqual(file, kinds.with_others(kinds.read(kinds.PAGE), file))
        # (A language more is written into the file only, and outlives a change of the page.)
        was = [{"id": "a", "name": {"en": "Old", "ja": "あ"}, "kinds": [{"id": "b", "name": {"en": "B", "de": "b"}}]}]
        page = [{"id": "a", "name": {"en": "New"}, "kinds": [{"id": "b", "name": {"en": "B"}}, {"id": "c", "name": {"en": "C"}}]}]
        self.assertEqual(kinds.with_others(page, was), [
            {"id": "a", "name": {"en": "New", "ja": "あ"},
             "kinds": [{"id": "b", "name": {"en": "B", "de": "b"}}, {"id": "c", "name": {"en": "C"}}]}])
        there = checks.places(kinds.FILE)
        self.assertLessEqual({"effect/stylize", "ae-plugin/tool", "font", "tool/mask-path"}, there)

    def test_a_website_instead_of_a_download(self):
        website = entry("com.example.tools", kind="ae-plugin", author={"name": "Example"}, follow=None,
                        category="tool", shelves=["ae-plugin/tool"], cover={"url": "pictures/tool.jpg"},
                        site="https://example.org/tools", sealed=True)

        def issues(**change):
            report = checks.Findings()
            checks.says(dict(website, **change), website["id"], [], None, report)
            return report.wrong

        self.assertEqual(issues(), [])
        self.assertTrue(issues(site="http://example.org"))
        self.assertTrue(issues(site="https://.."))
        self.assertTrue(issues(site="https://example.org/\x00"))
        self.assertTrue(issues(site="https://other@example.org"))
        self.assertTrue(issues(versions=[version("1.0.0")]))
        self.assertTrue(issues(follow="example/tools"))
        self.assertTrue(issues(site=None))
    def test_what_the_virus_scanner_says_counts(self):
        def said(code, text):
            findings, tool = checks.Findings(), Path(__file__)
            done = mock.Mock(returncode=code, stdout=text, stderr="")
            with mock.patch.object(checks.sys, "platform", "win32"), \
                    mock.patch.object(checks.subprocess, "run", return_value=done):
                checks.viruses("folder", findings, tool)
            return bool(findings.fine), bool(findings.look), bool(findings.wrong)

        self.assertEqual(said(0, "Scanning folder found no threats."), (True, False, False))
        self.assertEqual(said(0, "Scan skipped"), (False, True, False))
        self.assertEqual(said(2, "Threat  : Virus:DOS/EICAR_Test_File"), (False, False, True))
        self.assertEqual(said(2, "CmdTool: Failed with hr = 0x800106ba"), (False, True, False))

    def test_only_a_matching_clean_native_package_reaches_install_and_draw(self):
        release = version("1.0.0", level="native", fingerprint="abc", permissions=["ae_plugin"])
        listing = entry("com.example.paint", release)
        info = dict(id=listing["id"], version="1.0.0", level="native", fingerprint="abc", license="MIT",
                    asks=[{"key": "ae_plugin", "text": "can run"}], approval="approval")

        def fetch(_, market, file):
            with zipfile.ZipFile(file, "w") as archive:
                archive.writestr("windows/paint.aex", b"fixture")

        def attempt(change, clean):
            findings = checks.Findings()
            commands = []

            def invoke(bae, home, action, *args):
                commands.append(action)
                return 0, dict(info, **change)

            def scan(folder, report):
                commands.append("scan")
                return clean

            with mock.patch.multiple(checks, fetch=fetch, run=invoke, viruses=scan,
                                     draw=lambda *args: commands.append("draw")):
                checks.package("bae", listing, release, self.root, self.root, findings)
            return commands, findings

        for field in ("id", "version", "level", "license", "fingerprint", "asks"):
            with self.subTest(field=field):
                calls, report = attempt({field: [] if field == "asks" else "content"}, True)
                self.assertEqual(calls, ["info"])
                self.assertTrue(report.wrong)
        self.assertEqual(attempt({}, False)[0], ["info", "scan"])
        self.assertEqual(attempt({}, True)[0], ["info", "scan", "install", "enable", "draw", "remove"])

    def test_no_scanner_or_no_result_never_allows_installation(self):
        for platform, tool, failure in [("darwin", Path(__file__), None), ("win32", self.root / "absent", None),
                                        ("win32", Path(__file__), checks.subprocess.TimeoutExpired("scan", 600))]:
            findings = checks.Findings()
            with mock.patch.object(checks.sys, "platform", platform), mock.patch.object(checks.subprocess, "run", side_effect=failure):
                self.assertFalse(checks.viruses(self.root, findings, tool))
            self.assertTrue(findings.look or findings.wrong)

    def test_check_children_receive_only_their_own_environment(self):
        with mock.patch.dict(checks.os.environ, {"GITHUB_TOKEN": "unused", "OTHER": "private", "PATH": "tools"}, clear=True):
            with mock.patch.object(checks.subprocess, "run", return_value=mock.Mock(returncode=0, stdout="{}")) as run:
                checks.run("bae", self.root, "install", "fixture")
                env = run.call_args.kwargs["env"]
                self.assertEqual(env, {"BAE_HOME": str(self.root), "BAE_LANG": "en", "PATH": "tools"})
            with mock.patch.object(checks.subprocess, "Popen") as start, mock.patch.object(checks.Mcp, "call"):
                checks.Mcp("bae", self.root)
                self.assertEqual(start.call_args.kwargs["env"], env)

    def test_the_issue_calls_nobody(self):
        state = {"com.a.glow": {"tag": "v1", "failed": 3, "why": "`@somebody` broke\nit"}}
        text = follow.issue({"com.a.glow": {}}, state)
        self.assertNotIn("@", text)
        self.assertIn("`'＠somebody' broke it`", text)


if __name__ == "__main__":
    unittest.main()
