#!/bin/bash
set -euo pipefail
export XDG_RUNTIME_DIR="$RUNNER_TEMP/desktop"
mkdir -p "$XDG_RUNTIME_DIR" results
chmod 700 "$XDG_RUNTIME_DIR"
R=crates/bae-aex-runner
probe=unsupported_renderers_and_floaters_do_not_block_progress_or_rendering
run_check() {
  local name=$1
  shift
  "$@" 2>&1 | tee "results/$name.txt"
}
size_of_runner() {
  run_check "release-$1" cargo build --locked --release -p bae-aex-runner --bin bae-aex-runner
  echo "$1 $(wc -c < target/release/bae-aex-runner)" | tee -a results/bytes.txt
}
sudo apt-get update -q
sudo apt-get install -yq libasound2-dev libudev-dev pkg-config libwayland-dev libxkbcommon-dev libfontconfig1-dev libfreetype-dev fonts-liberation
bash .github/linux.sh
git apply -R .github/replies.patch
run_check build-old cargo build --locked -p bae-aex-runner --bin bae-aex-runner --example window_answers
if run_check old cargo test --locked -p bae-aex-runner --test suites "$probe" -- --exact --nocapture; then
  echo "expected old behavior to fail"
  exit 1
fi
grep -F 'test result: FAILED' results/old.txt
for name in AEGP_RegisterArtisan AEGP_RegisterInteractiveArtisan AEGP_ShowHideAllFloaters; do
  grep -F "answer $name 0" results/old.txt
done
git apply .github/replies.patch
run_check build-new cargo build --locked -p bae-aex-runner --bin bae-aex-runner --example window_answers
run_check new cargo test --locked -p bae-aex-runner --test suites "$probe" -- --exact --nocapture
grep -F 'test result: ok. 1 passed' results/new.txt
python3 "$R/gen/from_log.py" results/new.txt | tee results/parsed.txt
for name in AEGP_RegisterArtisan AEGP_RegisterInteractiveArtisan AEGP_ShowHideAllFloaters; do
  grep -Fx -- "- $name" results/parsed.txt
done
run_check suites cargo test --locked -p bae-aex-runner --lib interface::list -- --ignored --nocapture
python3 "$R/gen/interface.py" "$(find "$HOME/.cargo/registry/src" -type d -name after-effects-sys-0.4.0 -print -quit)" results/suites.txt
python3 "$R/gen/table.py" | tee results/table.txt
cp docs/reference/ae/plugin-interface.tsv results/
python3 -c 'from pathlib import Path
import subprocess as sp
path="docs/reference/ae/plugin-interface.tsv"
names={"AEGP_RegisterArtisan","AEGP_RegisterInteractiveArtisan","AEGP_ShowHideAllFloaters","PF_CreateNewAppProgressDialog","PF_AppProgressDialogUpdate","PF_ParamFlag_LAYER_PARAM_IS_TRACKMATTE","abort"}
def rows(text):
    return [r for r in text.splitlines()[1:] if r.split("\t")[3] in names]
generated=rows(Path(path).read_text())
committed=rows(sp.check_output(["git","show","HEAD:"+path]).decode())
assert len(generated)==7 and generated==committed, (generated,committed)
print("\n".join(generated))' | tee -a results/table.txt
lint=0
cargo clippy --locked -p bae-aex-runner --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" || lint=1
python3 .github/touched.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.txt
test "$lint" == 0
git apply -R .github/replies.patch
size_of_runner old
git apply .github/replies.patch
size_of_runner new
