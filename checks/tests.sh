set -eu -o pipefail
git apply checks/green.patch
cargo fmt -p bae-model -- --check >results/fmt.txt
cargo test --locked -p bae-model --lib -- large_layer_ opened_snapshot_keeps a_save_that_fails_leaves a_power_cut_leaves an_interrupted_package_save a_share_without_a_full_sync a_save_beyond_four_gigabytes a_save_is_added_at_the_end 2>&1|tee results/tests.txt
cargo test --locked -p bae-model --test loro_bytes 2>&1|tee results/loro.txt
cargo clippy --locked -p bae-model --all-targets -- -D warnings >results/clippy.txt 2>&1 || tail -70 results/clippy.txt
