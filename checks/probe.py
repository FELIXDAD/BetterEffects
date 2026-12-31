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
# Hold the last output after the plugin returns, without holding the runner.
p=Path('crates/bae-aex/src/effect.rs')
anchor='self.note_own(ctx.gpu, params, (steps[1], steps[2]));'
sub(p,anchor,r'''
        if let Some(dir) = std::env::var_os("GATE_DIR") {
            let dir = std::path::PathBuf::from(dir);
            let name = std::thread::current();
            let which = name.name();
            let path = params.effect.path.as_str();
            eprintln!("HAND {:?} {}",which,path);
            if which == Some("first") && path.ends_with("/b") {
                std::fs::write(dir.join("ready"), b"").unwrap();
                let start=std::time::Instant::now();
                while !dir.join("written").exists() {
                    assert!(start.elapsed()<std::time::Duration::from_secs(12),"second call did not write");
                    std::thread::sleep(std::time::Duration::from_micros(100));
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
                eprintln!("HELD {} us",start.elapsed().as_micros());
            }
            if which == Some("second") && path.ends_with("/a") {
                std::fs::write(dir.join("written"), b"").unwrap();
            }
        }
        '''+anchor)
s=p.read_text()
a=s.rindex('timing!(',0,s.index('"{}: frame at {} s rendered ahead:'))
s=s[:a]+'''eprintln!("HIT {} {}",params.effect.path.as_str(),params.comp_time.as_seconds());
            '''+s[a:]
a='let times = self.ahead_times(params);'
assert s.count(a)==1
s=s.replace(a,a+'''
        if params.aside && !times.is_empty() {
           eprintln!("STACK {} {}",params.effect.path.as_str(),params.comp_time.as_seconds());
        }
''')
p.write_text(s)

s=p.read_text()
a="let at = f.time.as_seconds();"
assert s.count(a)==1
p.write_text(s.replace(a,a+'''
        if !why.is_empty() {
            eprintln!("DISCARD {} {at} {why}",params.effect.path.as_str());
        }
'''))
