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
        // Keep animation phase independent of GPU readback time; slow the first edit.
        let slow=recording.saturating_sub(48).min(30) as f64;
        input.time=Some((recording as f64-slow)/30.+slow*0.006);
        if (28..85).contains(&recording) && let Some(at) = *PENDING_ROW_AT.lock().unwrap() {
            if recording==28 { input.events.push(egui::Event::PointerMoved(at)); }
            if recording==80 || recording==81 {
                input.events.push(egui::Event::PointerButton{pos:at,button:egui::PointerButton::Primary,pressed:recording==80,modifiers:egui::Modifiers::NONE});
            }
        } else if recording==85 {input.events.push(egui::Event::PointerGone);}
        if (82..110).contains(&recording) && !view.status.notice.is_empty() {
            view.status.notice_at=Some(std::time::Instant::now());
        } else { view.status.notice.clear(); }''')
once('let screenshot_shapes = (!screenshots.is_empty()).then(|| output.shapes.clone());','''if (24..28).contains(&recording) {
            for s in &output.shapes {
                if let egui::Shape::Text(label)=&s.shape && label.galley.text()=="Roto" {
                    let center=label.pos + label.galley.size()*0.5;
                    if s.clip_rect.contains(center) { *PENDING_ROW_AT.lock().unwrap()=Some(center); }
                }
            }
        }
        let screenshot_shapes = Some(output.shapes.clone());''')
once('                answer_screenshots(view, egui::ViewportId::ROOT, screenshots, image);','''                if presented {
                    eprintln!("PRESENTED {} {}x{} {:?}",recording,width,height,view.window.id());
                    if recording>=9 { save_presented(recording,&image); }
                    PRESENT_NO.fetch_add(1,std::sync::atomic::Ordering::Relaxed);
                    if recording==188 { std::process::exit(0); }
                }
                if !screenshots.is_empty() {
                    answer_screenshots(view, egui::ViewportId::ROOT, screenshots, image);
                }''')
mod.write_text(s, encoding='utf-8')
