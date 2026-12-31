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
