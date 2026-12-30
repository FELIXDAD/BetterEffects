set -eo pipefail
mode=$1
here=$PWD
out="$here/output"
mkdir -p "$out" "$RUNNER_TEMP/wave"
cp .github/{probe.py,cross.sh,edge.rs,crest.wgsl,fixed.py} "$RUNNER_TEMP/wave/"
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
    export WAVE_OUTPUT="$(cygpath -am "$out/$v")"
    mkdir -p "$out/$v"
    cargo test --locked -p bae-effects --test ae_golden -- --exact matches_after_effects --nocapture --test-threads=1 2>&1 | tee "$out/$v/out.log" || grep -q 'differs from AE:' "$out/$v/out.log"
    test -s "$out/$v/distort_wave_time_fine.png"
  else
    cargo-zigbuild test --target "$mac" --release --no-run --locked -p bae-effects --test ae_golden --message-format=json-render-diagnostics | jq -r 'select(.reason=="compiler-artifact" and .executable!=null and .target.name=="ae_golden" and .profile.test==true) | .executable' > "$out/bin.txt"
    cp "$(tail -1 "$out/bin.txt")" "$out/wave-$v"
    tar -C "$out" -czf "$out/$v.tgz" "wave-$v"
    rm "$out/wave-$v" "$out/bin.txt"
  fi
done
if [ "$mode" = windows ]; then
  git restore --worktree -- crates/bae-effects/tests/ae/golden.rs
  cp "$RUNNER_TEMP/wave/fixed.py" .github/probe.py
  cp "$RUNNER_TEMP/wave/crest.wgsl" .github/crest.wgsl
  cat "$RUNNER_TEMP/wave/edge.rs" >> crates/bae-effects/tests/distort.rs
  mkdir -p output/fixed
  export WAVE_OUTPUT="$(cygpath -am "$out/fixed")"
  cargo test --locked -p bae-effects --test distort wave_crest_preserves -- --nocapture > output/red.log 2>&1 || grep -q '1 failed' output/red.log
  tail -15 output/red.log
  python - <<'PY'
from pathlib import Path
p=Path('crates/bae-effects/src/effects/distort/warp.wgsl')
s=p.read_text()
needle='    return -sin(TAU * t);'
assert s.count(needle)==1
p.write_text(s.replace(needle,Path('.github/crest.wgsl').read_text()+needle))
PY
  python .github/probe.py
  cargo test --locked -p bae-effects --test distort wave_crest_preserves -- --nocapture
  cargo test --locked -p bae-effects --test ae_golden -- --exact matches_after_effects --nocapture --test-threads=1 2>&1 | tee output/fixed/out.log
fi
