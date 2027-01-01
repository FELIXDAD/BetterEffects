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
        // The first edit wakes a genuinely idle window. The fixture clock
        // samples sixty presented frames at identical instants on both runs.
        input.time=Some(recording as f64/60. + if recording>=13 {2.} else {0.});
        input.events.clear();
        input.events.push(egui::Event::PointerGone);
        view.status.notice.clear();''')
once('let screenshot_shapes = (!screenshots.is_empty()).then(|| output.shapes.clone());','let screenshot_shapes = Some(output.shapes.clone());')
once('                answer_screenshots(view, egui::ViewportId::ROOT, screenshots, image);','''                if presented {
                    eprintln!("PRESENTED {} {}x{} {:?}",recording,width,height,view.window.id());
                    if recording>=12 { save_presented(recording,&image); }
                    PRESENT_NO.fetch_add(1,std::sync::atomic::Ordering::Relaxed);
                    if recording==72 { std::process::exit(0); }
                }
                if !screenshots.is_empty() {
                    answer_screenshots(view, egui::ViewportId::ROOT, screenshots, image);
                }''')
mod.write_text(s, encoding='utf-8')

timeline=Path("crates/bae-ui-motion/src/timeline")
(timeline/'previous.rs').write_text((assets/'original.rs').read_text(encoding='utf-8'), encoding='utf-8')
mod=timeline/'mod.rs'
s=mod.read_text(encoding='utf-8')
once('mod peer_motion;', 'mod previous;\nmod peer_motion;')
mod.write_text(s,encoding='utf-8')
mod=timeline/'peer_motion.rs'
s=mod.read_text(encoding='utf-8')
once('pub(super) struct Motion {','pub(super) struct Motion {\n    previous: Option<Box<super::previous::Motion>>,')
once('        let i = self.track(path, "");\n        let row = &mut self.tracks[i];','''        if let Some(old) = &mut self.previous {
            let shown=old.bar(path, target, ink);
            if path.as_str().ends_with("/Star") {eprintln!("POSITION old {:.4} {:.4}",target.left(),shown.left());}
            return shown;
        }
        let i = self.track(path, "");
        let row = &mut self.tracks[i];''')
once('        row.bar = Some(shown);', '''        if path.as_str().ends_with("/Star") {eprintln!("POSITION new {:.4} {:.4}",target.left(),shown.left());}
        row.bar = Some(shown);''')
once('        if first {','''        if let Some(old) = &mut self.previous {old.key(key, index, first, center, ink); return None;}
        if first {''')
once('        let stage = cx.stage;', '''        if std::env::var_os("BAE_ORIGINAL").is_some() {
            return self.previous.get_or_insert_with(Default::default).begin(
                cx, comp, people, body, axis, offset, ui.input(|i|i.time), busy
            );
        }
        let stage = cx.stage;''')
once('        let mut repaint = false;', '''        if let Some(old) = &mut self.previous {return old.finish(ui, body, ui.input(|i|i.time));}
        let mut repaint = false;''')
mod.write_text(s,encoding='utf-8')
