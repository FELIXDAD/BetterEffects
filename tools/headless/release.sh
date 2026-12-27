#!/bin/bash
# The version without a window for a release of BAE, one command:
#
#   tools/headless/release.sh v0.2.6 [upload]
#
# Merges that release into `headless` and lets GitHub do the rest (headless-release.yml): build both
# systems, compare with the released full version, try the packages on machines that never had BAE.
# Any difference stops it: what the full version has and this one lacks is named in the results
# (branch tmp/headless-release-<tag>). With `upload` the packages go to the release's page when
# everything passed, without it they wait there for someone to look: run it again with `upload`.
set -euo pipefail
tag=$1 upload=${2:-look}
[[ $tag =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ && $upload =~ ^(look|upload)$ ]] || { sed -n 4p "$0"; exit 2; }
cd "$(git rev-parse --show-toplevel)"
[ -z "$(git status --porcelain -uno)" ] || { echo "there are changes here that are not committed"; exit 1; }
git fetch -q origin headless "refs/tags/$tag:refs/tags/$tag"
git switch -q headless && git merge -q --ff-only origin/headless
if ! git merge --no-edit "$tag"; then
  echo "Solve these, commit, and start again. docs/headless.md says what is different here, and why:"
  git diff --name-only --diff-filter=U; exit 1
fi
[ "$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)" = "${tag#v}" ] || { echo "the workspace is not version ${tag#v}"; exit 1; }
cargo metadata --locked --format-version 1 > /dev/null
python3 -m unittest discover -s tools/ci
printf '%s %s\n' "$tag" "$upload" > tools/headless/release.txt
git add tools/headless/release.txt
git commit -q --allow-empty -m "headless: $tag"
git push origin HEAD:headless
echo "Started. Results in about two hours: git fetch origin tmp/headless-release-$tag && git show FETCH_HEAD:results/checks.md"
