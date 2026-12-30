set -eo pipefail
mkdir -p output
python3 - <<'PY'
from pathlib import Path
p=Path('crates/bae-effects/Cargo.toml')
p.write_text(p.read_text().replace('[dev-dependencies]', '[dev-dependencies]\nbae-interop-ae.workspace = true'))
PY
function build_probe() {
  cargo test -p bae-effects --test psd_probe --no-run --message-format=json-render-diagnostics | jq -r 'select(.reason=="compiler-artifact" and .executable!=null and .target.name=="psd_probe") | .executable' > "$RUNNER_TEMP/paths"
  cp "$(tail -1 "$RUNNER_TEMP/paths")" "$1"
  tar -czf "output/$1.tgz" "$1"
  rm "$1"
}
files="crates/bae-interop-ae/src/aep.rs crates/bae-interop-psd/src/lib.rs crates/bae-interop-psd/src/styles.rs"
git restore --source HEAD^ --worktree -- $files
cargo test -p bae-interop-psd --test decoder aep_ > output/red.log 2>&1 || grep -q '2 failed' output/red.log
tail -25 output/red.log
grep -q '2 failed' output/red.log
build_probe before
git restore --source HEAD --worktree -- $files
cargo test -p bae-interop-psd --test decoder aep_ 2>&1 | tee output/green.log
cargo test -p bae-interop-ae --test import psd_layers_are_read_and_round_trip_through_a_new_aep 2>&1 | tee output/import.log
build_probe after
cargo clippy -p bae-interop-psd -p bae-interop-ae -p bae-model -p bae-motion --all-targets -- -D warnings
