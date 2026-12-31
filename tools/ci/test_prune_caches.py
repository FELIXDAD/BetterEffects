"""Tests for prune_caches.py: `python3 -m unittest discover -s tools/ci`."""

import contextlib
import io
import unittest
import urllib.error

from prune_caches import KEEP_REFS, delete_cache, doomed, list_caches, main


class Prune(unittest.TestCase):
    def test_only_caches_of_other_refs_are_deleted(self):
        caches = [
            {"id": 1, "ref": "refs/heads/dev", "key": "k"},
            {"id": 2, "ref": "refs/heads/tmp/experiment", "key": "k"},
            {"id": 3, "ref": "refs/heads/main", "key": "k"},
            {"id": 4, "ref": "refs/tags/v0.2.14", "key": "k"},
            {"id": 5, "ref": "refs/pull/3567/merge", "key": "k"},
            {"id": 6, "key": "k"},
        ]
        self.assertEqual(KEEP_REFS, ("refs/heads/main", "refs/heads/dev"))
        self.assertEqual([c["id"] for c in doomed(caches)], [2, 4, 5, 6])
        self.assertEqual(
            [c["id"] for c in doomed(caches, ("refs/heads/dev",))], [2, 3, 4, 5, 6]
        )

    def test_every_page_is_read(self):
        pages = []

        def call(url, token, method="GET"):
            pages.append(url.rsplit("page=", 1)[1])
            if len(pages) == 1:
                return {
                    "actions_caches": [
                        {"id": i, "ref": "refs/heads/tmp/x"} for i in range(100)
                    ]
                }
            return {"actions_caches": [{"id": 100, "ref": "refs/heads/tmp/x"}]}

        caches = list_caches("FELIXDAD/BetterEffects", "t", call=call)
        self.assertEqual(len(caches), 101)
        self.assertEqual(pages, ["1", "2"])

    def test_a_cache_evicted_meanwhile_is_not_an_error(self):
        def gone(url, token, method="GET"):
            raise urllib.error.HTTPError(url, 404, "Not Found", {}, None)

        self.assertFalse(delete_cache("o/r", 7, "t", call=gone))

        def broken(url, token, method="GET"):
            raise urllib.error.HTTPError(url, 403, "Forbidden", {}, None)

        with self.assertRaises(urllib.error.HTTPError):
            delete_cache("o/r", 7, "t", call=broken)

    def test_main_deletes_the_other_refs_and_a_dry_run_deletes_nothing(self):
        deleted = []
        caches = [
            {"id": 1, "ref": "refs/heads/dev", "key": "a", "size_in_bytes": 1024 * 1024},
            {"id": 2, "ref": "refs/heads/tmp/x", "key": "b", "size_in_bytes": 3 * 1024 * 1024},
        ]

        def call(url, token, method="GET"):
            if method == "DELETE":
                deleted.append(url.rsplit("/", 1)[1])
                return None
            return {"actions_caches": caches}

        env = {"GITHUB_REPOSITORY": "FELIXDAD/BetterEffects", "GH_TOKEN": "t"}
        printed = io.StringIO()
        with contextlib.redirect_stdout(printed):
            self.assertEqual(main([], environ=env, call=call), 0)
        self.assertEqual(deleted, ["2"])
        self.assertIn("deleted 1 caches (3.0 MiB); kept 1", printed.getvalue())

        deleted.clear()
        printed = io.StringIO()
        with contextlib.redirect_stdout(printed):
            self.assertEqual(main(["--dry-run"], environ=env, call=call), 0)
        self.assertEqual(deleted, [])
        self.assertIn("would delete 1 caches (3.0 MiB); kept 1", printed.getvalue())

    def test_without_a_repo_or_token_it_stops(self):
        for env in ({}, {"GITHUB_REPOSITORY": "o/r"}):
            with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
                main([], environ=env, call=lambda *a: None)
        with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
            main(["--repo", "o/r"], environ={}, call=lambda *a: None)


if __name__ == "__main__":
    unittest.main()
