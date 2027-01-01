from pathlib import Path
src=Path('apps/bae/src')
assets=Path('tools/ci')
def append(target,extra):
    target.write_text(target.read_text(encoding='utf-8')+'\n'+(assets/extra).read_text(encoding='utf-8'), encoding='utf-8')
append(src/'document.rs','capture_document.rs')
mod=src/'shell/mod.rs'
append(mod,'capture_shell.rs')
s=mod.read_text(encoding='utf-8')
def once(a,b):
    global s
    assert s.count(a)==1,a
    s=s.replace(a,b)
once('        self.show_storage_notice();\n        let Some(view) = self.view.as_mut() else {','''        self.show_storage_notice();
        let recording=PRESENT_NO.load(std::sync::atomic::Ordering::Relaxed);
        static LAST:std::sync::atomic::AtomicUsize=std::sync::atomic::AtomicUsize::new(usize::MAX);
        if LAST.swap(recording,std::sync::atomic::Ordering::Relaxed)!=recording {
            self.record_fixture(recording);
        }
        let Some(view) = self.view.as_mut() else {''')
once('        let mut input = view.egui_state.take_egui_input(&view.window);','''        let mut input = view.egui_state.take_egui_input(&view.window);
        view.window.request_redraw();
        // Record each transition once at 120 Hz for half and normal speed review.
        input.time=Some(recording as f64/120.);
        input.events.push(egui::Event::PointerGone);
        view.status.notice.clear();''')
once('let screenshot_shapes = (!screenshots.is_empty()).then(|| output.shapes.clone());','let screenshot_shapes = Some(output.shapes.clone());')
once('                answer_screenshots(view, egui::ViewportId::ROOT, screenshots, image);','''                if presented {
                    eprintln!("PRESENTED {} {}x{} {:?}",recording,width,height,view.window.id());
                    if recording>=9 { save_presented(recording,&image); }
                    PRESENT_NO.fetch_add(1,std::sync::atomic::Ordering::Relaxed);
                    if recording==172 { std::process::exit(0); }
                }
                if !screenshots.is_empty() {
                    answer_screenshots(view, egui::ViewportId::ROOT, screenshots, image);
                }''')
mod.write_text(s, encoding='utf-8')
