set -eo pipefail
mkdir -p output
effect=crates/bae-effects/src/effects/distort/warp.wgsl
cat .github/speed.rs >> crates/bae-effects/tests/distort.rs
for stage in before after; do
  if [ "$stage" = before ]; then rev=HEAD^;else rev=HEAD;fi
  git restore --source "$rev" --worktree -- "$effect"
  cargo test --locked -p bae-effects --test distort -- --exact wave_crest_speed --test-threads=1 --nocapture 2>&1 | tee "output/$stage.log"
  grep -q '1 passed' "output/$stage.log"
done
