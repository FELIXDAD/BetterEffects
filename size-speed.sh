set -euo pipefail
export CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_DEBUG=0
P="$RUNNER_TEMP"
function pick_revision() {
  git checkout --detach "$1"
  mkdir -p crates/bae-{motion,script,interop-ai,interop-ae}/examples
}
function probe() {
  local where="crates/bae-$1/examples/$2_probe.rs"
  case "$2" in
    commands) head -100 crates/bae-motion/tests/commands.rs > "$where" ;;
    script) sed -n '1,12p;26,124p' crates/bae-script/tests/scripts.rs > "$where" ;;
    ai) sed -n '23,67p' crates/bae-interop-ai/tests/paste.rs > "$where" ;;
    ae) head -127 crates/bae-interop-ae/tests/write_aep.rs > "$where" ;;
  esac
  cat "$P/$2_probe.rs" >> "$where"
  cargo build --locked --release -p "bae-$1" --example "$2_probe"
  cp "target/release/examples/$2_probe" "$P/$2-$3"
}
function native_paste() {
  cargo build --locked --release -p bae-motion --example ai_time
  cp target/release/examples/ai_time "$P/paste-$1"
}
function measure() {
  for version in old new new old old new; do
    echo "$1 $version"
    HOME="$BAE_HOME" ROUNDS=1 "$P/$1-$version" || { echo "timing failed $1"; failed=1; return 0; }
  done
}
failed=0
cargo test --locked --release -p bae-platform --lib both_logging_apis
pick_revision dd73784fadaa4508c087ed3e3d10f63868659aec
cp "$P/size_snapshot.rs" crates/bae-effects/examples/
CARGO_PROFILE_RELEASE_LTO=fat cargo build --release --locked -p bae-effects --example size_snapshot
for n in 1 2 3; do HOME="$BAE_HOME" target/release/examples/size_snapshot time; done
pick_revision d739b8b1f94cf56a6e38d6728291174eb8ead903
for version in old new; do
  if [[ "$version" == new ]]; then pick_revision dd73784fadaa4508c087ed3e3d10f63868659aec; fi
  cp "$P/modules_probe.rs" crates/bae-effects/examples/
  cargo build --release --locked -p bae-effects --example modules_probe
  cp target/release/examples/modules_probe "$P/modules-$version"
done
for version in old new new old old new; do HOME="$BAE_HOME" "$P/modules-$version" "$version"; done
pick_revision d739b8b1f94cf56a6e38d6728291174eb8ead903
probe interop-ae ae old
probe interop-ai ai old
native_paste old
probe motion commands old
probe script script old
pick_revision ac8a27b415083566f9fe9f27d491e472910751e4
probe motion commands new
probe script script new
measure commands
measure script
pick_revision 2d97dd4fe3b5c3c92fcca050cb1bba97d5f4655a
probe interop-ai ai new
native_paste new
measure ai
measure paste
pick_revision f1736b1d464006297c4726cb58fccaf2977a95de
probe interop-ae ae new
measure ae
pick_revision d739b8b1f94cf56a6e38d6728291174eb8ead903
cp "$P/models_probe.rs" crates/bae-render/examples/
for level in 3 s; do
  if [[ "$level" == 3 ]]; then tag=old; else tag=new; fi
  if [[ "$level" == 3 ]]; then
    cargo build --locked --release -p bae-render --example models_probe
  else
    cargo --config 'profile.release.package.bae-render.opt-level="s"' build --locked --release -p bae-render --example models_probe
  fi
  cp target/release/examples/models_probe "$P/models-$tag"
done
measure models
mkdir -p crates/bae-sync/examples
sed -n '1,218p' crates/bae-sync/tests/conflicts.rs | sed 's|^mod common;|#[path = "../tests/common/mod.rs"] mod common;|' > crates/bae-sync/examples/sync_probe.rs
cat "$P/sync_probe.rs" >> crates/bae-sync/examples/sync_probe.rs
cargo build --locked --release -p bae-sync --example sync_probe
cp target/release/examples/sync_probe "$P/sync-old"
cargo --config 'profile.release.package.bae-sync.opt-level="z"' build --locked --release -p bae-sync --example sync_probe
cp target/release/examples/sync_probe "$P/sync-new"
measure sync
exit "$failed"
