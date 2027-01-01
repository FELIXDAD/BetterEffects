#!/bin/bash
# Linux-only scaffolding for the platform loop, following the interface team's test job.
set -euo pipefail
src=crates/bae-aex-runner/src
sed -i 's/match \&self.backend {/match self.backend {/' "$src/gpu.rs"
printf '\nmod app {\n    pub(super) fn begin(_: usize) {}\n    pub(super) fn wake() {}\n    pub(super) fn in_front() -> bool { true }\n    pub(super) fn hand_over() {}\n    pub(super) fn run() { loop { super::tick(); std::thread::sleep(super::EVERY); } }\n}\n' >> "$src/stay.rs"
printf '\nmod system {\n    use super::*;\n    pub(super) fn program(is: &Path) -> Program { Program { text: is.as_os_str().as_encoded_bytes().to_vec() } }\n    pub(super) unsafe fn lead(_: *const c_void) {}\n}\n' >> "$src/stay/program.rs"
sed -i '/^\[profile.dev.package."\*"\]/{n;s/opt-level = 2/opt-level = 0/;}' Cargo.toml
