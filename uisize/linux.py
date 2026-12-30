"""linux.py: makes the shell compile for Linux in this thrown-away checkout, to run its tests: the system's dialogs, web views
and menus are stand-ins that do nothing. Nothing of this is committed."""
import os, re
def w(p, t): os.makedirs(os.path.dirname(p), exist_ok=True); open(p, "w").write(t)
def edit(p, *pairs):
    s = open(p).read()
    for a, b in pairs:
        assert a in s, (p, a); s = s.replace(a, b, 1)
    open(p, "w").write(s)
toml = '[package]\nname = "%s"\nversion = "0.0.1"\nedition = "2024"\npublish = false\nlicense = "MIT"\n[lib]\npath = "lib.rs"\n'
w("uisize/stubs/rfd/Cargo.toml", toml % "rfd"); w("uisize/stubs/wry/Cargo.toml", toml % "wry"); w("uisize/stubs/wry/lib.rs", "pub struct WebView;\n")
w("uisize/stubs/rfd/lib.rs", """use std::path::{Path, PathBuf};
#[derive(Default, Clone, Debug)] pub struct FileDialog;
impl FileDialog {
    pub fn new() -> Self { Self }
    pub fn add_filter(self, _: impl Into<String>, _: &[impl ToString]) -> Self { self }
    pub fn set_directory<P: AsRef<Path>>(self, _: P) -> Self { self }
    pub fn set_file_name(self, _: impl Into<String>) -> Self { self }
    pub fn set_title(self, _: impl Into<String>) -> Self { self }
    pub fn set_can_create_directories(self, _: bool) -> Self { self }
    pub fn set_parent<W>(self, _: &W) -> Self { self }
    pub fn pick_file(self) -> Option<PathBuf> { None }
    pub fn pick_files(self) -> Option<Vec<PathBuf>> { None }
    pub fn pick_folder(self) -> Option<PathBuf> { None }
    pub fn save_file(self) -> Option<PathBuf> { None }
}
pub enum MessageLevel { Info, Warning, Error }
pub enum MessageDialogResult { Yes, No, Ok, Cancel, Custom(String) }
#[derive(Default)] pub struct MessageDialog;
impl MessageDialog {
    pub fn new() -> Self { Self }
    pub fn set_level(self, _: MessageLevel) -> Self { self }
    pub fn set_title(self, _: impl Into<String>) -> Self { self }
    pub fn set_description(self, _: impl Into<String>) -> Self { self }
    pub fn show(self) -> MessageDialogResult { MessageDialogResult::Ok }
}
""")
edit("crates/bae-shell/Cargo.toml", ("[target.'cfg(any(target_os = \"macos\", windows))'.dependencies]\nrfd.workspace = true", "[target.'cfg(target_os = \"linux\")'.dependencies]\nrfd = { path = \"../../uisize/stubs/rfd\" }"),
     ("\nwry.workspace = true", "\nwry = { path = \"../../uisize/stubs/wry\" }"))
s = open("apps/bae/src/shell/mod.rs").read(); s, n = re.subn(r'#\[cfg\(any\(target_os = "macos", windows\)\)\]\nmod caps_lock;', "mod caps_lock;", s); assert n == 1; open("apps/bae/src/shell/mod.rs", "w").write(s)
s = open("apps/bae/src/shell/cep_cut.rs").read(); open("apps/bae/src/shell/cep_cut.rs", "w").write(s + """
#[cfg(target_os = "linux")]
mod platform {
    pub fn apply(_: &wry::WebView, _: [f64; 2], _: &[[f64; 4]], _: bool) {}
    pub fn forget(_: &wry::WebView) {}
}
""")
print("made for Linux")
if os.path.exists("apps/bae/src/acceptance/text_size.rs"):
    s = open("apps/bae/src/acceptance/mod.rs").read(); s, n = re.subn(r'#\[cfg\(any\(target_os = "macos", windows\)\)\]\nmod layout;', "mod layout;", s); assert n == 1; open("apps/bae/src/acceptance/mod.rs", "w").write(s)
