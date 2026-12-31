set -euo pipefail
source .github/functions.sh
mkdir -p measured/stack
git diff --exit-code HEAD -- apps crates
cargo build --locked --release -p bae-aex-runner --bin bae-aex-runner -p bae --bin bae 2>&1 | tee results/release-stack.txt
cp target/release/bae-aex-runner.exe target/release/bae.exe measured/stack/
wc -c measured/stack/{bae.exe,bae-aex-runner.exe} | tee results/bytes.txt
sha256sum measured/stack/*.exe | tee results/hashes.txt
