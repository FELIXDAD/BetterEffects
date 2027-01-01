#!/bin/bash
# Linux-only scaffolding for the platform loop, following the interface team's test job.
set -euo pipefail
src=crates/bae-aex-runner/src
sed -i 's/match \&self.backend {/match self.backend {/' "$src/gpu.rs"
printf '\nmod app {\n    pub(super) fn begin(_: usize) {}\n    pub(super) fn wake() {}\n    pub(super) fn in_front() -> bool { true }\n    pub(super) fn hand_over() {}\n    pub(super) fn run() { let _ = super::tick(); }\n}\n' >> "$src/stay.rs"
printf '\nmod system {\n    use super::*;\n    pub(super) fn program(is: &Path) -> Program { Program { text: is.as_os_str().as_encoded_bytes().to_vec() } }\n    pub(super) unsafe fn lead(_: *const c_void) {}\n}\n' >> "$src/stay/program.rs"
sed -i '/^\[profile.dev.package."\*"\]/{n;s/opt-level = 2/opt-level = 0/;}' Cargo.toml
# Let this test process find our own ELF fixture under the test bundle layout.
sed -i 's/cfg!(target_os = "macos") \&\& path.is_dir()/path.is_dir()/' crates/bae-aex-host/src/scan.rs

# Test-only address for the view fixture. There is no HWND or NSView on Linux.
# The probe records and compares this token and never calls a window system.
sed -i '/fn surface() -> Option<Self>/{n;s/None/Some(Self)/;}; /fn view(self)/{n;s/std::ptr::null_mut()/std::ptr::dangling_mut()/;}' "$src/stay.rs"
grep -A1 'fn surface() -> Option<Self>' "$src/stay.rs" | grep -F 'Some(Self)'
grep -A1 'fn view(self)' "$src/stay.rs" | grep -F 'dangling_mut'
