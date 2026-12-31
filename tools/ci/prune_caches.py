"""Deletes the GitHub Actions caches that branches other than main and dev saved.

CI keeps one build cache per platform, saved only on main and dev (ci.yml, ci-fast.yml,
ci-warm.yml). Any other branch whose workflow saves caches can fill the repository's 10 GiB
quota by itself, and GitHub then evicts the main/dev caches by last use: on 2026-12-31 all
17 caches (10.45 GiB) belonged to tmp/* branches that had already been deleted, and every
pull request compiled from cold. Run daily by ci-cache-clean.yml:

    python3 tools/ci/prune_caches.py --repo FELIXDAD/BetterEffects [--dry-run]

Needs a token with `actions: write` in GH_TOKEN or GITHUB_TOKEN.
"""

import argparse
import json
import os
import sys
import urllib.error
import urllib.request

API = "https://api.github.com"
KEEP_REFS = ("refs/heads/main", "refs/heads/dev")
PER_PAGE = 100


def kept(ref, keep_refs=KEEP_REFS):
    """Whether the cache of `ref` is one CI keeps."""
    return ref in keep_refs


def doomed(caches, keep_refs=KEEP_REFS):
    """The caches of `caches` (as GitHub lists them) to delete."""
    return [cache for cache in caches if not kept(cache.get("ref", ""), keep_refs)]


def megabytes(caches):
    """The total size of `caches` in MiB."""
    return sum(int(cache.get("size_in_bytes", 0)) for cache in caches) / (1024 * 1024)


def request(url, token, method="GET"):
    """The JSON body of `url`, or None when the answer has none."""
    req = urllib.request.Request(
        url,
        method=method,
        headers={
            "Authorization": f"Bearer {token}",
            "Accept": "application/vnd.github+json",
            "X-GitHub-Api-Version": "2022-11-28",
        },
    )
    with urllib.request.urlopen(req, timeout=60) as response:
        data = response.read()
    return json.loads(data) if data else None


def list_caches(repo, token, api=API, call=request):
    """Every cache of `repo`, all pages."""
    caches = []
    page = 1
    while True:
        url = f"{api}/repos/{repo}/actions/caches?per_page={PER_PAGE}&page={page}"
        body = call(url, token) or {}
        batch = body.get("actions_caches", [])
        caches.extend(batch)
        if len(batch) < PER_PAGE:
            return caches
        page += 1


def delete_cache(repo, cache_id, token, api=API, call=request):
    """Deletes one cache; False when GitHub no longer has it (evicted meanwhile)."""
    url = f"{api}/repos/{repo}/actions/caches/{cache_id}"
    try:
        call(url, token, "DELETE")
    except urllib.error.HTTPError as error:
        if error.code == 404:
            return False
        raise
    return True


def main(argv=None, environ=os.environ, call=request):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--repo", default=environ.get("GITHUB_REPOSITORY", ""))
    parser.add_argument(
        "--keep",
        action="append",
        default=[],
        help="ref whose caches are kept (repeatable; default: refs/heads/main and refs/heads/dev)",
    )
    parser.add_argument("--dry-run", action="store_true", help="list what would be deleted")
    args = parser.parse_args(argv)
    if not args.repo:
        parser.error("--repo or GITHUB_REPOSITORY is required")
    token = environ.get("GH_TOKEN") or environ.get("GITHUB_TOKEN")
    if not token:
        parser.error("GH_TOKEN or GITHUB_TOKEN is required")
    api = environ.get("GITHUB_API_URL", API)
    keep_refs = tuple(args.keep) or KEEP_REFS

    caches = list_caches(args.repo, token, api=api, call=call)
    remove = doomed(caches, keep_refs)
    for cache in remove:
        line = f"{cache.get('ref', '?')}  {cache.get('key', '?')}  {megabytes([cache]):.1f} MiB"
        if args.dry_run:
            print(f"would delete {line}")
        elif delete_cache(args.repo, cache["id"], token, api=api, call=call):
            print(f"deleted {line}")
        else:
            print(f"already gone {line}")
    verb = "would delete" if args.dry_run else "deleted"
    print(
        f"{verb} {len(remove)} caches ({megabytes(remove):.1f} MiB); "
        f"kept {len(caches) - len(remove)} on {', '.join(keep_refs)}"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
