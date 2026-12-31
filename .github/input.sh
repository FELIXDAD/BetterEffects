#!/bin/bash
set -euo pipefail
export XDG_RUNTIME_DIR="$RUNNER_TEMP/desktop"
mkdir -p "$XDG_RUNTIME_DIR" results
chmod 700 "$XDG_RUNTIME_DIR"
R=crates/bae-aex-runner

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
sudo apt-get install -yq libasound2-dev libudev-dev pkg-config libwayland-dev libxkbcommon-dev libfontconfig1-dev libfreetype-dev fonts-liberation mesa-vulkan-drivers
bash .github/linux.sh
mkdir -p "$RUNNER_TEMP/kit" "$RUNNER_TEMP/writer"
export BAE_AEX_RUNNER="$PWD/target/debug/bae-aex-runner" BAE_AEX_TEST_WRITER="$RUNNER_TEMP/writer/aeio_reader.plugin" BAE_EXAMINER="$RUNNER_TEMP/kit"
printf '%s\n' 'mod install;' '#[test]' 'fn install_writer_reader() {' '    let path = std::path::PathBuf::from(std::env::var_os("BAE_AEX_TEST_WRITER").unwrap());' '    assert_eq!(install::install_entry(path.parent().unwrap(),"aeio_reader",Some("WriterMain")),path);' '}' > crates/bae-aex-runner/tests/aeio_writer_fixture.rs
export BAE_GPU_BACKEND=vulkan
check_c() {
    local tag=$1
    shift
    if run_check "$tag" cargo test --locked "$@" --nocapture; then
        [[ "$tag" != old-* ]] || return 1
        grep -F 'test result: ok. 1 passed' "results/$tag.txt"
    else
        [[ "$tag" == old-* ]] || return 1
        grep -F 'test result: FAILED. 0 passed; 1 failed' "results/$tag.txt"
    fi
}
run_roles() {
    local side=$1
    run_check "build-$side" cargo build --locked -p bae-aex-runner --example aeio_reader --bin bae-aex-runner
    unset BAE_EXAMINER
    check_c "$side-reader" -p bae-aex-runner --test aeio_open a_reader_can_verify --
    check_c "$side-image" -p bae-aex-runner --lib image_readback_is_per_spec --
    check_c "$side-directx" -p bae-aex-runner --test declares_directx the_directx_framework_and_render --
    export BAE_EXAMINER="$RUNNER_TEMP/kit/$side"
    mkdir -p "$BAE_EXAMINER"
    check_c "$side-movie" -p bae-aex --lib b3ow_keeps_the_first_frame -- --ignored --test-threads=1
    cp "$BAE_EXAMINER/answers.tsv" "results/$side-writer.tsv"
    unset BAE_EXAMINER
}
patches=(.github/reader.patch .github/movie.patch .github/framework.patch)
git apply -R "${patches[@]}"
run_check prepare cargo build --locked -p bae-aex-runner --example aeio_reader --bin bae-aex-runner
run_check fixture cargo test --locked -p bae-aex-runner --test aeio_writer_fixture -- --nocapture
run_roles old
git apply "${patches[@]}"
run_roles new
check_c timing -p bae-aex-runner --lib movie_queries_keep_fractional --
check_c layout -p bae-aex-runner --lib movie_sound_layout_roundtrips --
rm "$R/tests/aeio_writer_fixture.rs"
run_check suites cargo test --locked -p bae-aex-runner --lib interface::list -- --ignored --nocapture
python3 "$R/gen/interface.py" "$(find "$HOME/.cargo/registry/src" -type d -name after-effects-sys-0.4.0 -print -quit)" results/suites.txt
python3 "$R/gen/table.py" | tee results/table.txt
cp docs/reference/ae/plugin-interface.tsv results/
failed=0
python3 -c 'from pathlib import Path
import subprocess as sp
path="docs/reference/ae/plugin-interface.tsv"
names=set(Path(".github/input-names.txt").read_text().splitlines()+Path(".github/output-names.txt").read_text().splitlines()+["DirectX 12"])
def rows(text):
    return [r for r in text.splitlines()[1:] if r.split("\t")[3] in names]
generated=rows(Path(path).read_text())
committed=rows(sp.check_output(["git","show","HEAD:"+path]).decode())
print("\n".join(generated))
assert len(generated)==30 and generated==committed, set(generated)^set(committed)' 2>&1 | tee -a results/table.txt || failed=1
lint=0
cargo clippy --locked -p bae-aex-runner -p bae-aex -p bae-aex-host --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" || lint=1
python3 .github/lines.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.txt || failed=1
git restore docs/reference/ae/plugin-interface.tsv
git apply -R "${patches[@]}"
size_of_runner old
git apply "${patches[@]}"
size_of_runner new
test "$lint" == 0 && test "$failed" == 0
