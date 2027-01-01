#!/bin/bash
set -euo pipefail
export XDG_RUNTIME_DIR="$RUNNER_TEMP/desktop"
mkdir -p "$XDG_RUNTIME_DIR" results
chmod 700 "$XDG_RUNTIME_DIR"
R=crates/bae-aex-runner
run_check() {
  local name=$1
  shift
  "$@" > "results/$name.txt" 2>&1 || { tail -45 "results/$name.txt"; return 1; }
  tail -4 "results/$name.txt"
}
compile_probe() {
  run_check "build-$1" cargo build --locked -p bae-aex-runner --bin bae-aex-runner --example monitor_answers
}
measure_runner() {
  run_check "release-$1" cargo build --locked --release -p bae-aex-runner --bin bae-aex-runner
  echo "$1 $(wc -c < target/release/bae-aex-runner)" | tee -a results/bytes.txt
}
sudo apt-get update -q
sudo apt-get install -yq libasound2-dev libudev-dev pkg-config libwayland-dev libxkbcommon-dev libfontconfig1-dev libfreetype-dev 
bash .github/linux.sh
red() {
  local name=$1
  shift
  if run_check "old-$name" "$@"; then exit 1; fi
  grep -F '0 passed; 1 failed;' "results/old-$name.txt"
}
green() {
  local name=$1
  shift
  run_check "$name" "$@" || return 1
  grep -E '[1-9][0-9]* passed; 0 failed;' "results/$name.txt"
}
lint=0
cp "$R/src/aegp/menus.rs" "$RUNNER_TEMP/before-0"
sed -i 's/NEXT.store(FIRST, Ordering::Relaxed);/NEXT.store(FIRST+1, Ordering::Relaxed);/' "$R/src/aegp/menus.rs"
cp "$R/src/host/beside.rs" "$RUNNER_TEMP/before-1"
sed -i 's/let stack = if layer == here {/let stack = if true {/' "$R/src/host/beside.rs"
cp "$R/src/aegp/idle_effects.rs" "$RUNNER_TEMP/before-2"
sed -i 's/false, true);/false, false);/' "$R/src/aegp/idle_effects.rs"
menulocal=(cargo test --locked -p bae-aex-runner --lib menu_descriptions_are_local_to_each_effect_in_a_file)
nested=(cargo test --locked -p bae-aex-runner --lib cross_layer_calls_rebase_the_stack_for_nested_requests)
idle=(cargo test --locked -p bae-aex-runner --lib resident_calls_request_the_current_stack_only_for_live_handles)
red menulocal "${menulocal[@]}" || lint=1
red nested "${nested[@]}" || lint=1
red idle "${idle[@]}" || lint=1
cp "$RUNNER_TEMP/before-0" "$R/src/aegp/menus.rs"
cp "$RUNNER_TEMP/before-1" "$R/src/host/beside.rs"
cp "$RUNNER_TEMP/before-2" "$R/src/aegp/idle_effects.rs"
green menulocal "${menulocal[@]}" || lint=1
green nested "${nested[@]}" || lint=1
green idle "${idle[@]}" || lint=1
green hooks cargo test --locked -p bae-aex-runner --lib commands_are_shown_and_run || lint=1
green states cargo test --locked -p bae-aex --lib menus_in_one_file_have_independent_states || lint=1
d=apps/bae/src/shell
sed -i '36{/^#\[cfg/d;}' "$d/dialogs.rs"
sed -i 's/libc::_exit(1)/std::process::exit(1)/' "$d/leaving.rs"
sed -i 's/^mod cep_cut;$/mod cep_cut {pub fn before_the_first() {}}/' "$d/mod.rs"
printf '\nmod caps_lock {pub fn on()->bool {false}}\nmod rfd {
pub enum MessageLevel{Error}
pub struct MessageDialog;
impl MessageDialog{
 pub fn new()->Self{Self}
 pub fn set_title(self,_: impl AsRef<str>)->Self{self}
 pub fn set_description(self,_: impl AsRef<str>)->Self{self}
 pub fn set_level(self,_: MessageLevel)->Self{self}
 pub fn show(self){}
}
pub struct FileDialog;
impl FileDialog{
 pub fn new()->Self{Self}
 pub fn set_parent<T>(self,_:&T)->Self{self}
 pub fn set_directory(self,_:&std::path::Path)->Self{self}
 pub fn set_file_name(self,_:String)->Self{self}
 pub fn add_filter(self,_:impl AsRef<str>,_: &[&str])->Self{self}
 pub fn pick_folder(self)->Option<std::path::PathBuf>{None}
 pub fn pick_file(self)->Option<std::path::PathBuf>{None}
 pub fn save_file(self)->Option<std::path::PathBuf>{None}
}
}\n' >> "$d/mod.rs"
cargo clippy --locked -p bae-shell --lib --no-deps --message-format=json > "$RUNNER_TEMP/shell.jsonl" || lint=1
sed -i 's,crates/bae-shell/../../apps/bae/,apps/bae/,g' "$RUNNER_TEMP/shell.jsonl"
python3 .github/touched.py "$RUNNER_TEMP/shell.jsonl" | tee results/clippy-shell.txt || lint=1
cargo clippy --locked -p bae-aex-runner -p bae-aex-host -p bae-aex -p bae-ui-motion -p bae-script --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" || lint=1
python3 .github/touched.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.txt || lint=1
measure_runner idlecall
git apply -R .github/idlecall.patch
measure_runner crosscall
git apply -R .github/crosscall.patch
measure_runner effmenu
git apply -R .github/effmenu.patch
measure_runner old
exit "$lint"
