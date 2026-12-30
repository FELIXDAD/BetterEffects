#!/bin/bash
# check.sh <step>...: in the checkout; words to ../r/log.txt
export CARGO_TERM_COLOR=never R=$PWD/../r; S=$PWD/uisize/stubcc; chmod +x $S
for t in x86_64_pc_windows_msvc aarch64_apple_darwin; do export CC_$t=$S CXX_$t=$S AR_$t=$S RANLIB_$t=$S; done
run() { echo "### $*"; ( "$@" ) 2>&1 | grep -vE '^warning: missing .\[lints|^ *(Compiling|Downloaded|Downloading|Checking|Updating|Locking|Adding|Fresh) |\.\.\. ok$|^ALSA lib' | tail -150; echo "### EXIT ${PIPESTATUS[0]}"; } 
one() { case $1 in
  win) git checkout -q -f HEAD -- crates apps Cargo.lock; run cargo clippy --locked --no-deps --all-targets --target x86_64-pc-windows-msvc -p bae-prefs -p bae-ui -p bae-ui-motion -p bae-ui-collab -p bae-shell -- -D warnings;;
  mac) git checkout -q -f HEAD -- crates apps Cargo.lock; run cargo clippy --locked --no-deps --all-targets --target aarch64-apple-darwin -p bae-prefs -p bae-ui -p bae-ui-motion -p bae-ui-collab -p bae-shell -- -D warnings;;
  fmt) run cargo fmt --all --check;;
  ui) run cargo test --locked -p bae-prefs -p bae-ui -p bae-ui-collab --lib;;
  motion) run cargo test --locked --features bae-gpu/vulkan -p bae-ui-motion --lib -- chinese dialogs scriptui panels toolbar viewer::bar viewer::tests::resolution start;;
  shell) grep -q 'uisize/stubs' crates/bae-shell/Cargo.toml || run python3 -I uisize/linux.py; run cargo test --features bae-gpu/vulkan -p bae-shell --lib -- floating:: cep:: screen_tests acceptance::tools acceptance::narrow_window acceptance::layout acceptance::dialogs acceptance::settings acceptance::appearance_preferences acceptance::shortcuts_dialog acceptance::i18n_scan;;
  five) grep -q 'uisize/stubs' crates/bae-shell/Cargo.toml || run python3 -I uisize/linux.py; run cargo test --features bae-gpu/vulkan --no-fail-fast -p bae-shell --lib -- faces_give_way jsx_folder_settings switches_respond:: gets_back_what_they_copied ui_text_glyphs acceptance::narrow_window acceptance::collab_faces;;
  fivebefore) rm -rf ../u; cp -r uisize ../u; b=$(cat uisize/base); git checkout -q -f HEAD -- crates apps Cargo.lock; git fetch -q --depth 1 origin $b && git checkout -q -f FETCH_HEAD || return; rm -rf uisize; cp -r ../u uisize; echo "before is $(git rev-parse HEAD)"; run python3 -I uisize/linux.py; run cargo test --features bae-gpu/vulkan --no-fail-fast -p bae-shell --lib -- faces_give_way jsx_folder_settings switches_respond:: gets_back_what_they_copied ui_text_glyphs; git checkout -q -f HEAD; rm -rf uisize;;
  whole) grep -q 'uisize/stubs' crates/bae-shell/Cargo.toml || run python3 -I uisize/linux.py; run timeout 2400 cargo test --features bae-gpu/vulkan --no-fail-fast -p bae-shell --lib;;
  fits) export BAE_TEXT_REPORT=$R/text; mkdir -p $BAE_TEXT_REPORT; grep -q 'uisize/stubs' crates/bae-shell/Cargo.toml || run python3 -I uisize/linux.py; run cargo test --features bae-gpu/vulkan -p bae-shell --lib -- acceptance::text_size acceptance::layout;;
  same) rm -rf ../u ../before ../after target/debug/bae; cp -r uisize ../u; git checkout -q -f HEAD -- crates apps Cargo.lock; run python3 -I uisize/linux.py; run cargo build -p bae -p bae-gpu --features bae-gpu/vulkan; mv target/debug/bae ../after || return
    b=$(cat uisize/base); git fetch -q --depth 1 origin $b && git checkout -q -f FETCH_HEAD || return; rm -rf uisize; cp -r ../u uisize; echo "before is $(git rev-parse HEAD)"; run python3 -I uisize/linux.py; run cargo build -p bae -p bae-gpu --features bae-gpu/vulkan; mv target/debug/bae ../before || return
    cmp ../before ../after && echo "THE SAME PROGRAM TWICE"; rm -rf $R/same; mkdir -p $R/same; ONLY_SAME=1 run python3 ../u/shots.py ../before ../after $R/same; git checkout -q -f HEAD; rm -rf uisize;;
esac; }
for s in "$@"; do t0=$SECONDS; one $s >> $R/log.txt; echo "### $s took $((SECONDS-t0)) s" >> $R/log.txt; done
