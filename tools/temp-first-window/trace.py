from pathlib import Path
def edit(path,pattern,extra):
    f=Path("apps/bae/src/"+path)
    s=f.read_text()
    assert pattern in s
    f.write_text(s.replace(pattern,pattern+"\n"+extra,1))
def mark(op):
    return 'eprintln!("PROBE '+op+' {} {}ms",std::thread::current().name().unwrap_or("?"),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis());'
edit("shell/mod.rs","pub fn run(mut app: App, global: &GlobalOptions, prefs: Arc<bae_prefs::PrefsStore>) -> ExitCode {",mark('boot'))
edit("shell/mod.rs","let window = match self.create_window(event_loop) {".replace('let window = match self.create_window(event_loop) {','fn resumed(&mut self, event_loop: &ActiveEventLoop) {'),mark('window'))
edit("shell/mod.rs","                frame.present();\n                drew = before.elapsed();",'static FIRST: std::sync::Once=std::sync::Once::new(); FIRST.call_once(||{'+mark('first')+'});')
edit("shell/mod.rs","fn set_notice(&mut self, text: String) {",'if text.contains("template") || text.contains("Template") || text.contains("模板"){'+mark('notice')+'}')
doc=Path("apps/bae/src/document.rs").read_text()
line=next(l for l in doc.splitlines() if 'pub fn load_template(' in l)
edit("document.rs",line,mark('reading')+'if path.ends_with("Slow.aep"){ std::thread::sleep(std::time::Duration::from_secs(7)); }')
edit("ui/workspace.rs","fn status_bar(ui: &mut egui::Ui, status: &StatusInfo) -> Option<Invocation> {",'if status.notice.contains("template") || status.notice.contains("模板"){static SHOWN: std::sync::Once=std::sync::Once::new();SHOWN.call_once(||{'+mark('visible')+'});}')
edit("recent.rs","pub fn load(dirs: &bae_platform::AppDirs) -> Vec<RecentProject> {",mark("recent"))
