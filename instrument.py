from pathlib import Path
def edit(path,old,new):
    p=Path("crates")/path
    s=p.read_text()
    assert s.count(old)==1,(p,old)
    p.write_text(s.replace(old,new))
edit('bae-aex-host/src/scan.rs','cfg!(target_os = "macos") && path.is_dir()', '(cfg!(target_os = "macos") || path.ends_with("TakesMemory.plugin")) && path.is_dir()')
path='bae-aex-runner/examples/takes_memory.rs'
edit(path,'const TAKES: i32 = 1000;', 'const TAKES: i32 = 1;')
edit(path,r'format!("{}\n", std::process::id())',r'format!("{} {} {:?}\n",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis(),unsafe {std::slice::from_raw_parts(from.data.cast::<u8>(),4)})')
for path,anchor,trace in [
('bae-ui-motion/src/render_queue/chrome.rs','let mut buttons = vec![(', 'if !p.running && p.queued > 0 {let c=button(1.0).center(); eprintln!("POINT RENDER {} {}", c.x,c.y);}'),
('bae-ui-motion/src/timeline/header.rs','let p = ui.painter().with_clip_rect(ruler);','eprintln!("POINT RULER {} {} {}",ruler.left()+15.,ruler.top()+19.,ruler.right()-15.);'),
('bae-ui/src/dock.rs','tab_rects.push((tab.panel_index, tab_rect));','eprintln!("POINT TAB {} {} {}",tab_rect.center().x,tab_rect.center().y,tab.title());')]:
    edit(path,anchor,trace+'\n'+anchor)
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
# The Linux build has no native dialogs or CEP surfaces. No test opens either.
shell=Path('apps/bae/src/shell')
p=shell/'mod.rs'
cfg='#[cfg(any(target_os = "macos", windows))]\n'
s=p.read_text().replace(cfg+'mod caps_lock;', 'mod caps_lock;').replace('mod cep_cut;',cfg+'mod cep_cut;')
s+="""
#[cfg(target_os = "linux")]
mod rfd {
    pub enum MessageLevel { Error }
    pub struct MessageDialog;
    impl MessageDialog {
        pub fn new() -> Self {Self}
        pub fn set_title(self, _:impl AsRef<str>)->Self {self}
        pub fn set_description(self, s:impl AsRef<str>)->Self {eprintln!("Dialog: {}",s.as_ref());self}
        pub fn set_level(self,_:MessageLevel)->Self {self}
        pub fn show(self){panic!("native message dialog")}
    }
    pub struct FileDialog;
    impl FileDialog {
        pub fn new()->Self {Self}
        pub fn set_parent<T>(self,_:&T)->Self {self}
        pub fn set_directory(self,_:impl AsRef<std::path::Path>)->Self {self}
        pub fn set_file_name(self,_:impl AsRef<str>)->Self {self}
        pub fn add_filter(self,_:impl AsRef<str>,_:&[&str])->Self {self}
        pub fn pick_folder(self)->Option<std::path::PathBuf>{panic!("pick_folder")}
        pub fn pick_file(self)->Option<std::path::PathBuf>{panic!("pick_file")}
        pub fn save_file(self)->Option<std::path::PathBuf>{panic!("save_file")}
    }
}
"""
p.write_text(s)
p=shell/'dialogs.rs'
p.write_text(p.read_text().replace(cfg+'pub(crate) fn in_a_window()', 'pub(crate) fn in_a_window()'))
p=shell/'leaving.rs'
p.write_text(p.read_text().replace('libc::_exit(1)','std::process::exit(1)'))
