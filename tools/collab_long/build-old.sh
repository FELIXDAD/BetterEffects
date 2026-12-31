#!/usr/bin/env bash
set -euo pipefail
cargo build --locked -p bae-hub --example history_probe
cp target/debug/examples/history_probe "$RUNNER_TEMP/current"
for n in 14 15 13 16; do
    tag=v0.2.$n
    old="$RUNNER_TEMP/link$n"
    ref="refs/tags/$tag"
    if [[ $n == 16 ]] && ! git ls-remote --exit-code origin "$ref"; then
        ref=005f09183741dae5101b424ae3b878a91c495d67
        echo '0.2.16 release unavailable. Using candidate four.'
    fi
    git fetch --no-tags --depth=1 "https://github.com/$GITHUB_REPOSITORY.git" "$ref"
    git worktree add --detach "$old" FETCH_HEAD
    git -C "$old" rev-parse HEAD
    mkdir -p "$old/services/bae-hub/examples"
    cp services/bae-hub/examples/history_probe.rs "$old/services/bae-hub/examples/"
    args=(--example history_probe)
    if [[ $n == 14 || $n == 15 ]]; then
        cp tools/collab_long/old_link.rs "$old/services/bae-hub/examples/old_link.rs"
        args+=(--example old_link)
    fi
    printf '\n[profile.dev.package."*"]\nopt-level = 0\n' >> "$old/.cargo/config.toml"
    (cd "$old" && CARGO_PROFILE_DEV_OPT_LEVEL=0 cargo build --locked -p bae-hub "${args[@]}")
    if [[ $n == 14 || $n == 15 ]]; then
        cp "$old/target/debug/examples/old_link" "old$n"
    fi
    cp "$old/target/debug/examples/history_probe" "$RUNNER_TEMP/$tag"
    git worktree remove --force "$old"
done
"$RUNNER_TEMP/current" serve "$RUNNER_TEMP/current" "$RUNNER_TEMP"/v0.2.{13,14,15,16}
