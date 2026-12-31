#!/usr/bin/env bash
set -euo pipefail
for n in 14 15; do
    tag=v0.2.$n
    old="$RUNNER_TEMP/link$n"
    git fetch --no-tags --depth=1 "https://github.com/$GITHUB_REPOSITORY.git" "refs/tags/$tag"
    git worktree add --detach "$old" FETCH_HEAD
    git -C "$old" rev-parse HEAD
    mkdir -p "$old/services/bae-hub/examples"
    cp tools/collab_long/old_link.rs "$old/services/bae-hub/examples/old_link.rs"
    printf '\n[profile.dev.package."*"]\nopt-level = 0\n' >> "$old/.cargo/config.toml"
    (cd "$old" && CARGO_PROFILE_DEV_OPT_LEVEL=0 cargo build --locked -p bae-hub --example old_link)
    cp "$old/target/debug/examples/old_link" "old$n"
    git worktree remove --force "$old"
done
