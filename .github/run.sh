set -eo pipefail
mkdir -p output
source .github/cross.sh
sed -i '/^\[dev-dependencies\]/a bae-interop-ae.workspace = true' crates/bae-effects/Cargo.toml
for tag in after;do
  ref=HEAD
  if [ "$tag" = before ]; then ref=HEAD^; fi
  git restore --source "$ref" --worktree -- crates/bae-effects/src/categories/simulation/particles/weather.wgsl
  cargo-zigbuild test --target aarch64-apple-darwin --release --no-run -p bae-effects --test simulation --test weather_frames --test weather_cost --message-format=json-render-diagnostics | jq -r 'select(.reason=="compiler-artifact" and .executable!=null and .profile.test==true) | [.target.name,.executable] | @tsv' > "$RUNNER_TEMP/paths"
  mkdir -p "$RUNNER_TEMP/bin"
  while read -r name path; do cp "$path" "$RUNNER_TEMP/bin/$name"; done < "$RUNNER_TEMP/paths"
  tar -C "$RUNNER_TEMP/bin" -czf output/$tag.tgz simulation weather_cost weather_frames
done
