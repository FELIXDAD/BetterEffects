set -eo pipefail
mkdir -p output
cat .github/speed.rs >> crates/bae-effects/tests/distort.rs
python .github/probe.py
effect=crates/bae-effects/src/effects/distort/warp.wgsl
if [ "$1" = windows ];then
  mkdir -p output/wave
  export WAVE_OUTPUT="$(cygpath -am "$PWD/output/wave")"
  git restore --source HEAD^ --worktree -- "$effect"
  cargo test --locked -p bae-effects --test distort wave_crest_speed -- --nocapture --test-threads=1 2>&1 |tee output/before.log
  git restore --source HEAD --worktree -- "$effect"
  cargo test --locked -p bae-effects --test distort wave_crest_ -- --nocapture --test-threads=1 2>&1 |tee output/after.log
  cargo test --locked -p bae-effects --test ae_golden -- --exact matches_after_effects --nocapture --test-threads=1 2>&1 | tee output/wave/out.log
  cargo test --locked -p bae-effects --test simulation weather_ -- --nocapture --test-threads=1 2>&1 |tee output/weather.log
  cargo test --locked -p bae-effects --test noise_grain remove_grain_draws -- --nocapture --test-threads=1 2>&1 |tee output/grain.log
  exit
fi
source .github/cross.sh
sed -i '/^\[dev-dependencies\]/a bae-interop-ae.workspace = true' crates/bae-effects/Cargo.toml
for tag in before after;do
  ref=HEAD
  if [ "$tag" = before ]; then ref=HEAD^; fi
  git restore --source "$ref" --worktree -- "$effect" crates/bae-effects/src/categories/simulation/particles/weather.wgsl crates/bae-effects/src/categories/noise_grain/grain/{grain,remove}.wgsl
  cargo-zigbuild test --target aarch64-apple-darwin --release --no-run -p bae-effects --test simulation --test noise_grain --test distort --test ae_golden --test weather_frames --test weather_cost --message-format=json-render-diagnostics | jq -r 'select(.reason=="compiler-artifact" and .executable!=null and .profile.test==true) | [.target.name,.executable] | @tsv' > "$RUNNER_TEMP/paths"
  mkdir -p "$RUNNER_TEMP/bin"
  while read -r name path; do cp "$path" "$RUNNER_TEMP/bin/$name"; done < "$RUNNER_TEMP/paths"
  tar -C "$RUNNER_TEMP/bin" -czf output/$tag.tgz simulation noise_grain distort ae_golden weather_cost weather_frames
done
