from pathlib import Path
def edit(path,old,new):
    p=Path("crates")/path
    s=p.read_text()
    assert s.count(old)==1,(p,old)
    p.write_text(s.replace(old,new))
# Neither a panel plug-in nor a plug-in with its own device. Fail if either is called.
r=Path("crates/bae-aex-runner/src")
with (r/"stay.rs").open('a') as f:
    f.write("""
#[cfg(target_os="linux")]
mod app {
    pub fn begin(_:usize) {unreachable!()}
    pub fn run() {unreachable!()}
    pub fn wake() {unreachable!()}
    pub fn in_front()->bool {unreachable!()}
    pub fn hand_over() {unreachable!()}
}
""")
edit("bae-aex-runner/src/stay/program.rs","PROGRAM.get_or_init(|| system::program(is));","let _ = (is,code);")
edit("bae-aex-runner/src/stay/program.rs","unsafe { system::lead(code) };","")
p=r/"gpu.rs"
p.write_text(p.read_text().replace('match &self.backend {','match &self.backend {\n            #[cfg(target_os="linux")] _ => unreachable!(),'))
