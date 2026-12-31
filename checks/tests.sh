set -eu -o pipefail
git apply checks/open-red.patch checks/save-red.patch
filters=(opened_snapshot_keeps large_layer_is_one_seekable)
cargo test --locked -p bae-model --lib --no-run > results/unit-build.txt 2>&1 || { tail -60 results/unit-build.txt;exit 1; }
for test in "${filters[@]}";do
 if cargo test --locked -p bae-model --lib "$test" 2>&1|tee -a results/red.txt;then echo "OLD passed unexpectedly $test";fi
done
git apply -R checks/open-red.patch checks/save-red.patch
git apply checks/green.patch
cargo fmt -p bae-model -- --check >results/fmt.txt || cat results/fmt.txt
cargo test --locked -p bae-model --lib -- large_layer_ opened_snapshot_keeps a_save_that_fails_leaves a_power_cut_leaves an_interrupted_package_save a_share_without_a_full_sync a_save_beyond_four_gigabytes a_save_is_added_at_the_end 2>&1|tee results/tests.txt
cargo clippy --locked -p bae-model --all-targets -- -D warnings >results/clippy.txt 2>&1 || tail -70 results/clippy.txt
