"""Headless CI only. Native dialogs panic. No document, sync, CLI or file code under test is replaced."""
from pathlib import Path
shell = Path("apps/bae/src/shell")
p = shell / "mod.rs"
s = p.read_text().replace("mod cep_cut;", '#[cfg(not(target_os = "linux"))]\nmod cep_cut;')
s += '''
#[cfg(target_os = "linux")]
mod caps_lock {pub fn on() -> bool {false}}
#[cfg(target_os = "linux")]
mod rfd {
    use std::path::{Path, PathBuf};
    pub enum MessageLevel { Error }
    pub struct MessageDialog;
    impl MessageDialog {
        pub fn new() -> Self {panic!("unexpected dialog")}
        pub fn set_level(self,_:MessageLevel)->Self {self}
        pub fn set_title(self,_:impl AsRef<str>)->Self {self}
        pub fn set_description(self,_:impl AsRef<str>)->Self {self}
        pub fn show(self) {}
    }
    pub struct FileDialog;
    impl FileDialog {
        pub fn new() -> Self {panic!("unexpected file dialog")}
        pub fn set_parent<T>(self,_:&T)->Self {self}
        pub fn set_directory(self,_:&Path)->Self {self}
        pub fn add_filter(self,_:&str,_:&[&str])->Self {self}
        pub fn set_file_name(self,_:String)->Self {self}
        pub fn pick_folder(self)->Option<PathBuf>{None}
        pub fn pick_file(self)->Option<PathBuf>{None}
        pub fn save_file(self)->Option<PathBuf>{None}
    }
}
'''
p.write_text(s)
with (shell/"dialogs.rs").open("a") as f:
    f.write('\n#[cfg(target_os="linux")]\npub fn in_a_window() -> bool {panic!("unexpected dialog")}\n')
with Path("crates/bae-shell/Cargo.toml").open("a") as f:
    f.write('\n[target.\'cfg(target_os = "linux")\'.dependencies]\nlibc.workspace = true\n')
# The candidate includes a desktop CEP test in the lib test module.
# Expose the existing cross-platform dock accessor to test builds too.
p = shell.parent / "ui/workspace.rs"
s = p.read_text()
needle = '#[cfg(any(windows, target_os = "macos"))]\n    pub fn dock_mut('
assert s.count(needle) == 1
p.write_text(s.replace(needle, needle.replace('any(windows', 'any(test, windows')))
