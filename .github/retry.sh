set -euo pipefail
source .github/functions.sh
mkdir -p measured/stack
cp crates/bae-aex-runner/Cargo.toml measured/base.toml
python -m pip install pillow comtypes psutil
if [[ -f .github/input_probe.rs ]]; then
  cp .github/input_probe.rs crates/bae-aex-runner/examples/input_probe.rs
  printf '\n[[example]]\nname = "input_probe"\ncrate-type = ["cdylib"]\n' >> crates/bae-aex-runner/Cargo.toml
  cargo build --locked -p bae-aex-runner --example input_probe --example stays
  rm crates/bae-aex-runner/examples/input_probe.rs
  cp measured/base.toml crates/bae-aex-runner/Cargo.toml
fi
git diff --exit-code HEAD -- apps crates
cargo build --locked --release -p bae-aex-runner --bin bae-aex-runner -p bae --bin bae 2>&1 | tee results/release-stack.txt
cp target/release/bae-aex-runner.exe target/release/bae.exe measured/stack/
wc -c measured/stack/{bae.exe,bae-aex-runner.exe} | tee results/bytes.txt
sha256sum measured/stack/*.exe | tee results/hashes.txt
