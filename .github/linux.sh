#!/bin/bash
# Linux-only scaffolding for the platform loop, following the interface team's test job.
set -euo pipefail
src=crates/bae-aex-runner/src
sed -i 's/match \&self.backend {/match self.backend {/' "$src/gpu.rs"
printf '\nmod app {\n    pub(super) fn begin(_: usize) {}\n    pub(super) fn wake() {}\n    pub(super) fn in_front() -> bool { true }\n    pub(super) fn hand_over() {}\n    pub(super) fn run() {}\n}\n' >> "$src/stay.rs"
printf '\nmod system {\n    use super::*;\n    pub(super) fn program(is: &Path) -> Program { Program { text: is.as_os_str().as_encoded_bytes().to_vec() } }\n    pub(super) unsafe fn lead(_: *const c_void) {}\n}\n' >> "$src/stay/program.rs"
sed -i '/^\[profile.dev.package."\*"\]/{n;s/opt-level = 2/opt-level = 0/;}' Cargo.toml
# Only the CI stand-in for the native window returns a sentinel.
sed -i '/pub(crate) fn surface() -> Option<Self>/{n;s/None/Some(Self)/;}; /pub(crate) fn view(self) -> \*mut std::ffi::c_void/{n;s/std::ptr::null_mut()/std::ptr::dangling_mut::<u8>().cast()/;}' "$src/stay.rs"
# Identical substitutes for platform-only UI on Linux. No renderer changes.
shell=apps/bae/src/shell
sed -i 's/^mod cep_cut;/#[cfg(any(windows, target_os = "macos"))] mod cep_cut;/' "$shell/mod.rs"
sed -i '36d' "$shell/dialogs.rs"
sed -i '/^winit.workspace = true/a libc.workspace = true' crates/bae-shell/Cargo.toml
printf '%s\n' '
mod caps_lock { pub fn on() -> bool { false } }
mod rfd {
    pub enum MessageLevel { Error }
    pub struct MessageDialog;
    impl MessageDialog {
        pub fn new() -> Self { Self }
        pub fn set_title(self, _: &str) -> Self { self }
        pub fn set_level(self, _: MessageLevel) -> Self { self }
        pub fn set_description(self, _: impl AsRef<str>) -> Self { self }
        pub fn show(self) {}
    }
    pub struct FileDialog;
    impl FileDialog {
        pub fn new() -> Self { Self }
        pub fn set_parent<T>(self, _: &T) -> Self { self }
        pub fn set_directory(self, _: &std::path::Path) -> Self { self }
        pub fn add_filter(self, _: &str, _: &[&str]) -> Self { self }
        pub fn set_file_name(self, _: String) -> Self { self }
        pub fn pick_folder(self) -> Option<std::path::PathBuf> { None }
        pub fn pick_file(self) -> Option<std::path::PathBuf> { None }
        pub fn save_file(self) -> Option<std::path::PathBuf> { None }
    }
}' >> "$shell/mod.rs"
sed -i '/^winit = /s/"rwh_06"/"rwh_06", "x11"/' Cargo.toml
