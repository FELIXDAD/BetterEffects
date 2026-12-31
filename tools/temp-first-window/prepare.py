from pathlib import Path
import sys
def patch(path,a,b):
    f=Path(path)
    text=f.read_text()
    assert a in text,a
    f.write_text(text.replace(a,b,1))
shell='apps/bae/src/shell/mod.rs'
if 'fallback' in sys.argv:
    patch('crates/bae-ui-motion/Cargo.toml','[dev-dependencies]', '[dev-dependencies]\nbae-host.workspace = true')
    src=Path('tools/temp-first-window/start.rs').read_text()
    for file,name in [('apps/bae/src/files.rs','template_path'),(shell,'media_folders')]:
        text=Path(file).read_text()
        i=text.index('fn '+name+'(')
        src+='\n'+text[i:text.index('\n}',i)+2]+'\n'
    f=Path("crates/bae-ui-motion/examples/first_window.rs")
    f.parent.mkdir(exist_ok=True)
    f.write_text(src)
else:
    patch('crates/bae-shell/Cargo.toml','muda.workspace = true','muda = {workspace=true, features=["gtk3"]}\ngtk = "0.18"')
    patch('crates/bae-shell/Cargo.toml','\nwinit.workspace = true','\nwinit = { workspace=true, features=["x11"] }')
    patch('apps/bae/src/main.rs','pub fn main() -> ExitCode {','pub fn main() -> ExitCode { gtk::init().unwrap();')
    for s,stage in [('let settings = prefs.current();','prefs'),('Document::load_template(path).map','template'),('let root = dirs.cache.clone();','audio-cache'),('app.insert_resource(bae_ui_motion::disk_frames::DiskFrames::new(', 'frames'),('bae_ui::settings::apply(&prefs.current());','colors'),('document.set_undo_limit(prefs.current().levels_of_undo());','undo')]:
        patch(shell,s,'eprintln!("PHASE '+stage+'"); '+s)
    patch(shell,'                frame.present();\n                drew = before.elapsed();','                frame.present();\n                eprintln!("PHASE ready");\n                std::process::exit(0);\n                drew = before.elapsed();')
