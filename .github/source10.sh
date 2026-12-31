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

export BAE_AEX_RUNNER="$PWD/target/debug/bae-aex-runner" BAE_GPU_BACKEND=vulkan
export BAE_AEX_TEST_MOVIE="$RUNNER_TEMP/movie/aeio_reader.plugin" BAE_AEX_TEST_STILL="$RUNNER_TEMP/still/aeio_reader.plugin" BAE_AEX_TEST_IMPORT="$RUNNER_TEMP/import/aeio_reader.plugin"
mkdir -p "$RUNNER_TEMP/movie" "$RUNNER_TEMP/still" "$RUNNER_TEMP/import"
printf '%s\n' 'mod install;' '#[test]' 'fn install_examples() {' ' for (var, symbol) in [("BAE_AEX_TEST_MOVIE","GeneralMain"), ("BAE_AEX_TEST_STILL","StillMain"), ("BAE_AEX_TEST_IMPORT","ImportMain")] {' '    let path=std::path::PathBuf::from(std::env::var_os(var).unwrap());' '    assert_eq!(install::install_entry(path.parent().unwrap(),"aeio_reader",Some(symbol)),path);' ' }' '}' > "$R/tests/aeio_fixture.rs"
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

run_check prepare cargo build --locked -p bae-aex-runner --example aeio_reader --bin bae-aex-runner
run_check fixture cargo test --locked -p bae-aex-runner --test aeio_fixture -- --nocapture
rm "$R/tests/aeio_fixture.rs"

file=crates/bae-aex/src/reader.rs
inject_probe() {
    sed -i '$d' "$file"
    cat "$@" >> "$file"
    echo '}' >> "$file"
}
git apply -R .github/cache10.patch .github/comp10.patch
check_c old-comp -p bae-aex-runner --lib import_slots_reject_stale --
cp .github/movie10.txt "$file"
inject_probe .github/bench10-movie.rs
check_c old-cache -p bae-aex --lib empty_aeio_cache_needs_one_probe --
check_c before-movie -p bae-aex --lib sdk_c_existing_movie_cost --
git restore "$file"
git apply .github/cache10.patch .github/comp10.patch
check_c new-comp -p bae-aex-runner --lib import_slots_reject_stale --
inject_probe .github/bench10-movie.rs .github/bench10-still.rs
failed=0
check_c new-cache -p bae-aex --lib empty_aeio_cache_needs_one_probe -- || failed=1
check_c normal-cache -p bae-aex --lib those_that_ask_for_idle_time -- || failed=1
check_c after-movie -p bae-aex --lib sdk_c_existing_movie_cost -- || failed=1
check_c process-count -p bae-aex --lib sdk_c_still_sequence_process_count -- || failed=1
git restore "$file"
# TEST_INSERT
run_check suites cargo test --locked -p bae-aex-runner --lib interface::list -- --ignored --nocapture
python3 "$R/gen/interface.py" "$(find "$HOME/.cargo/registry/src" -type d -name after-effects-sys-0.4.0 -print -quit)" results/suites.txt
python3 "$R/gen/table.py" | tee results/table.txt
cp docs/reference/ae/plugin-interface.tsv results/
python3 -c 'from pathlib import Path
import subprocess as sp
path="docs/reference/ae/plugin-interface.tsv"
names=set(Path(".github/input-names.txt").read_text().splitlines()+Path(".github/output-names.txt").read_text().splitlines()+Path(".github/extra-names.txt").read_text().splitlines()+["DirectX 12"])
def rows(text):
    return [r for r in text.splitlines()[1:] if r.split("\t")[3] in names]
generated=rows(Path(path).read_text())
committed=rows(sp.check_output(["git","show","HEAD:"+path]).decode())
print("\n".join(generated))
assert len(generated)==36 and generated==committed, set(generated)^set(committed)' 2>&1 | tee -a results/table.txt || failed=1

lint=0
cargo clippy --locked -p bae-aex-runner -p bae-aex -p bae-aex-host -p bae-media --all-targets --no-deps --message-format=json > "$RUNNER_TEMP/lints.jsonl" || lint=1
python3 .github/lines.py "$RUNNER_TEMP/lints.jsonl" | tee results/clippy.txt || failed=1

size_of_runner new
test "$lint" == 0 && test "$failed" == 0
