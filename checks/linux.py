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
from pathlib import Path
import shutil
base=Path('crates/bae-ui-motion/src')
def sub(p,a,b):
 p=Path(p)
 s=p.read_text()
 assert s.count(a)==1,(p,a,s.count(a))
 p.write_text(s.replace(a,b))
# The CI fixture needs only CPU PF_Cmd_RENDER. No app, stay or hardware backend on Linux.
p=Path('crates/bae-aex-runner/src')
with (p/'stay.rs').open('a') as f:f.write('''
#[cfg(target_os="linux")]
mod app {
 pub fn begin(_:usize){unreachable!()}
 pub fn run(){unreachable!()}
 pub fn wake(){unreachable!()}
 pub fn hand_over(){unreachable!()}
 pub fn in_front()->bool{false}
}
''')
with (p/'stay/program.rs').open('a') as f:f.write('''
#[cfg(target_os="linux")]
mod system {
 pub fn program(_: &std::path::Path) -> super::Program {unreachable!()}
 pub unsafe fn lead(_: *const std::ffi::c_void){unreachable!()}
}
''')
p=p/'gpu.rs'
p.write_text(p.read_text().replace('match &self.backend {','match &self.backend {\n #[cfg(target_os="linux")] _=>unreachable!(),'))
sub('crates/bae-aex-host/src/scan.rs','cfg!(target_os = "macos") && path.is_dir()','path.is_dir()')
