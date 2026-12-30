#!/bin/bash
# warm.sh <part> <n>: before train.sh, when push.sh was called with HOLD=1: compiles what this machine will test from the code as it is now, then waits for refs/heads/tmp/go-<n> (go.sh <n> <commit>) and takes that commit. Every step looks first whether it is there already.
set +e; part=$1; n=$2; here=$(cd "$(dirname "$0")" && pwd); go() { git ls-remote origin "refs/heads/tmp/go-$n" 2>/dev/null | cut -f1; }
case $part in linux) l=l;; win-a) l=a;; win-b) l=b;; mac-b) l=n;; *) l=m;; esac
case $part in win-b|mac|linux) [ -n "$(go)" ] || cargo clippy --color never --locked --no-deps $(tr -d '\r' < "$here/clippy.txt") --all-targets > ../warm.log 2>&1; esac
while IFS='|' read -u 3 -r parts what; do case " $parts " in *" $l "*) ;; *) continue;; esac; [ -z "$(go)" ] || break
  what=" $what "; what=${what%% -- *}; case "$what" in *" build "*) continue;; esac; s=$SECONDS; cargo test --color never --locked --no-run $what >> ../warm.log 2>&1 < /dev/null; echo "$? $((SECONDS-s))s$what"
done 3< <(tr -d '\r' < "$here/tests.txt" | grep -v '^#')
date -u +"%H:%M:%S warm"; for i in $(seq 900); do c=$(go); [ -n "$c" ] && break; sleep 10; done; [ -n "$c" ] || { echo "nothing came"; exit 1; }
git fetch -q --depth 1 origin "$c" && git checkout -q -f "$c" && [ "$(git rev-parse HEAD)" = "$c" ] && date -u +"%H:%M:%S goes with $c"
