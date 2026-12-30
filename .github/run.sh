set -eo pipefail
mode=$1
mkdir -p output/14
effect=crates/bae-effects/src/effects/distort/warp.wgsl
if [ "$mode" = windows ]; then
  export WAVE_OUTPUT="$(cygpath -am "$PWD/output/14")"
  git restore --source HEAD^ --worktree -- "$effect"
  cargo test --locked -p bae-effects --test distort wave_crest_preserves -- --nocapture > output/red.log 2>&1 || grep -q '1 failed' output/red.log
  tail -15 output/red.log
  git restore --source HEAD --worktree -- "$effect"
  cargo test --locked -p bae-effects --test distort wave_crest_preserves -- --nocapture
  python .github/probe.py
  cargo test --locked -p bae-effects --test ae_golden -- --exact matches_after_effects --nocapture --test-threads=1 2>&1 | tee output/14/out.log
else
  source .github/cross.sh
  python3 - <<'PY'
from pathlib import Path
p=Path('crates/bae-effects/Cargo.toml')
p.write_text(p.read_text().replace('[dev-dependencies]', '[dev-dependencies]\nbae-interop-ae.workspace = true'))
PY
  files="crates/bae-interop-ae/src/aep.rs crates/bae-interop-psd/src/lib.rs crates/bae-interop-psd/src/styles.rs"
  git restore --source HEAD^ --worktree -- $files
  function build_final() {
    cargo-zigbuild test --target aarch64-apple-darwin --release --no-run -p bae-effects --test psd_probe --message-format=json-render-diagnostics | jq -r 'select(.reason=="compiler-artifact" and .executable!=null and .target.name=="psd_probe") | .executable' > "$RUNNER_TEMP/paths"
    mkdir -p output/final
    cp "$(tail -1 "$RUNNER_TEMP/paths")" "output/final/$1"
    tar -C output/final -czf "output/final/$1.tgz" "$1"
    rm "output/final/$1"
  }
  cat .github/speed.rs >> crates/bae-effects/tests/distort.rs
  git restore --source HEAD^ --worktree -- "$effect"
  build_final before
  cargo-zigbuild test --target aarch64-apple-darwin --release --no-run --locked -p bae-effects --test distort --message-format=json-render-diagnostics | jq -r 'select(.reason=="compiler-artifact" and .executable!=null and .target.name=="distort" and .profile.test==true) | .executable' > "$RUNNER_TEMP/paths"
  cp "$(tail -1 "$RUNNER_TEMP/paths")" output/before
  git restore --source HEAD --worktree -- "$effect"
  python .github/probe.py
  cargo-zigbuild test --target aarch64-apple-darwin --release --no-run --locked -p bae-effects --test ae_golden --test distort --message-format=json-render-diagnostics | jq -r 'select(.reason=="compiler-artifact" and .executable!=null and .profile.test==true) | [.target.name,.executable] | @tsv' > "$RUNNER_TEMP/paths"
  while read -r name path; do cp "$path" "output/$name"; done < "$RUNNER_TEMP/paths"
  tar -C output -czf output/14.tgz ae_golden distort before
  rm output/ae_golden output/distort output/before
  git restore --source HEAD --worktree -- $files
  build_final after
fi
