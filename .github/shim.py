from pathlib import Path
import re, json, sys

def replace(file, anchor, code):
    p = Path(file)
    s = p.read_text()
    assert s.count(anchor) == 1, (file, anchor)
    p.write_text(s.replace(anchor, code))
replace('Cargo.toml', 'features = ["rwh_06"] }','features = ["rwh_06", "x11"] }')
replace('Cargo.toml','[profile.dev.package."*"]\nopt-level = 2','[profile.dev.package."*"]\nopt-level = 0')
replace('crates/bae-shell/Cargo.toml','bae-gpu.workspace = true','bae-gpu = { workspace = true, features = ["vulkan"] }')
# The release shell only ships on macOS and Windows. Fail if a desktop dialog
# is ever reached while exercising the real headless UI on Linux.
shell = 'apps/bae/src/shell/'
cfg = '#[cfg(any(target_os = "macos", windows))]\n'
replace(shell+'mod.rs', cfg+'mod caps_lock;\nmod cep_cut;', 'mod caps_lock;')
replace(shell+'dialogs.rs',cfg+'pub(crate) fn in_a_window()', 'pub(crate) fn in_a_window()')
replace(shell+'leaving.rs','libc::_exit(1)', 'std::process::exit(1)')
with open(shell+'mod.rs','a') as f:
    f.write('''
#[cfg(target_os = "linux")]
mod rfd {
    pub enum MessageLevel { Error }
    pub struct MessageDialog;
    impl MessageDialog {
        pub fn new() -> Self { panic!("unexpected message dialog") }
        pub fn set_level(self, _: MessageLevel) -> Self { self }
        pub fn set_title(self, _: impl AsRef<str>) -> Self { self }
        pub fn set_description(self, _: impl AsRef<str>) -> Self { self }
        pub fn show(self) {}
    }
    pub struct FileDialog;
    impl FileDialog {
        pub fn new() -> Self { panic!("unexpected file dialog") }
        pub fn set_parent<T>(self, _: &T) -> Self { self }
        pub fn set_directory(self, _: impl AsRef<std::path::Path>) -> Self { self }
        pub fn add_filter(self, _: &str, _: &[&str]) -> Self { self }
        pub fn set_file_name(self, _: String) -> Self { self }
        pub fn pick_folder(self) -> Option<std::path::PathBuf> { None }
        pub fn pick_file(self) -> Option<std::path::PathBuf> { None }
        pub fn save_file(self) -> Option<std::path::PathBuf> { None }
    }
}
''')

# The integration branch at fe2560742d9 needs the one-line sync fix
# from 134339c11e7 in order to build the app. No edits to v0.2.15.
file='apps/bae/src/document.rs'
if 'team_changed: bool' in Path(file).read_text():
    replace(file, 'self.keep_offline_edits();\n            outcome.status_changed = true;\n            return Some(SyncPump {', 'self.keep_offline_edits();\n            outcome.status_changed = true;\n            return Some(SyncPump {\n                team_changed: true,')
