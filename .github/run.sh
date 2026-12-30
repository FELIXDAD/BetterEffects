set -eo pipefail
mode=$1
here=$PWD
out="$here/output"
mkdir -p "$out" "$RUNNER_TEMP/wave"
cp .github/{probe.py,cross.sh} "$RUNNER_TEMP/wave/"
git fetch --no-tags --depth=1 origin refs/tags/v0.2.11:refs/tags/v0.2.11 refs/tags/v0.2.12:refs/tags/v0.2.12 refs/tags/v0.2.13:refs/tags/v0.2.13 refs/heads/next/0.2.14:refs/remotes/origin/next/0.2.14
if [ "$mode" = linux ]; then
  source "$RUNNER_TEMP/wave/cross.sh"
  mac=aarch64-apple-darwin
fi
for v in 11 12 13 14; do
  ref="v0.2.$v"
  if [ "$v" = 14 ]; then ref=origin/next/0.2.14; fi
  git restore --worktree -- crates/bae-effects/tests/ae/golden.rs
  git switch --detach "$ref"
  echo "Case $v"
  python "$RUNNER_TEMP/wave/probe.py"
  if [ "$mode" = windows ]; then
    export WAVE_OUTPUT="output/$v"
    mkdir -p "$WAVE_OUTPUT"
    cargo test --locked -p bae-effects --test ae_golden -- --exact matches_after_effects --nocapture --test-threads=1 2>&1 | tee "$WAVE_OUTPUT/out.log" || grep -q 'differs from AE:' "$WAVE_OUTPUT/out.log"
    test -s "$WAVE_OUTPUT/distort_wave_time_fine.png"
  else
    cargo-zigbuild test --target "$mac" --release --no-run --locked -p bae-effects --test ae_golden --message-format=json-render-diagnostics | jq -r 'select(.reason=="compiler-artifact" and .executable!=null and .target.name=="ae_golden" and .profile.test==true) | .executable' > "$out/bin.txt"
    cp "$(tail -1 "$out/bin.txt")" "$out/wave-$v"
    tar -C "$out" -czf "$out/$v.tgz" "wave-$v"
    rm "$out/wave-$v" "$out/bin.txt"
  fi
done
