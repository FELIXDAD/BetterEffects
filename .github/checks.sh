#!/bin/bash
set -euo pipefail
R=crates/bae-aex-runner
S=crates/bae-ui-motion
mkdir -p results
run() {
  local name=$1
  shift
  "$@" 2>&1 | tee "results/$name.txt"
}
red() {
  local name=$1
  shift
  if run "old-$name" "$@"; then echo "$name should fail before the change"; exit 1; fi
  grep -F 'test result: FAILED' "results/old-$name.txt"
}
build() {
  run "build-$1" cargo build --locked -p bae-aex-runner --bin bae-aex-runner --example monitor_answers --example field_answers
}
edit() {
  local f=$1
  shift
  git apply --whitespace=nowarn "$@" ".github/$f.patch"
}
before() {
  edit keys -R
  edit settings -R
  edit notify -R
}
bytes() {
  mkdir -p "measured/$1"
  run "release-$1" cargo build --locked --release -p bae -p bae-aex-runner --bin bae --bin bae-aex-runner
  cp target/release/{bae,bae-aex-runner}.exe "measured/$1/"
  wc -c "measured/$1"/*.exe | tee -a results/bytes.txt
}
crate_args=(-p bae-aex-host -p bae-aex-runner -p bae-aex -p bae-ui-motion)
sed -i '/^\[profile.dev.package."\*"\]/{n;s/opt-level = 2/opt-level = 0/;}' Cargo.toml
ok=0
run clippy cargo clippy --locked "${crate_args[@]}" --all-targets --no-deps -- -D warnings || ok=1
run build-retest cargo build --locked -p bae-aex-runner --bin bae-aex-runner --example monitor_answers --example window_answers
run monitor cargo test --locked -p bae-aex-runner --test stays a_queue_listener_stays_without_an_idle_hook -- --nocapture
python -m pip install -q pillow comtypes psutil
run pipl python -u .github/playback.py --install
before
bytes before
edit notify
edit settings
edit keys
bytes after
run playback python -u .github/playback.py
exit "$ok"
