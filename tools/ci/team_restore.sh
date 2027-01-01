set -euo pipefail
git restore --source=HEAD --staged --worktree -- crates services/bae-hub Cargo.toml Cargo.lock
git restore --source=030fd16eef4e2d5315ab0615c8d2e676991a42fd --staged --worktree -- Cargo.lock crates/bae-model/src/asset.rs crates/bae-model/src/asset/places.rs crates/bae-platform crates/bae-ui-collab crates/bae-sync/src/{connection,error,hub,lib}.rs
git restore --source=HEAD^ --staged --worktree -- crates/bae-shell/Cargo.toml
# Keep the desktop's test-only Hub dependency free of CLI defaults.
sed -i '/^bae-hub = /s/ }/, default-features = false }/' crates/bae-shell/Cargo.toml
sed -i '/^pub mod history;/a pub mod http_head;' crates/bae-sync/src/lib.rs
