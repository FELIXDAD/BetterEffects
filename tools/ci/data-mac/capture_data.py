"""Only applied in a temporary workflow. Save frames from a real native shell after presentation."""
from pathlib import Path


def inject(path, edits=(), append=""):
    file = Path(path)
    text = file.read_text(encoding="utf-8")
    for before, after in edits:
        assert text.count(before) == 1, (file, before)
        text = text.replace(before, after)
    file.write_text(text + "\n" + append, encoding="utf-8")


motion = Path("crates/bae-ui-motion/src")
inject(motion / "dialogs/mod.rs", append="""
pub fn data_gradient(resources: &Resources, show: bool) {
    let dialogs = shared(resources);
    let mut d = dialogs.lock();
    if show {
        assert!(d.open.is_none());
        let g = gradient_editor::GradientEditor::of_tool(&crate::tools::Paint::default(), false);
        d.open = Some(Dialog::GradientEditor(Box::new(g)));
    } else {
        assert!(matches!(d.open.take(), Some(Dialog::GradientEditor(_))));
    }
}
""")
inject(motion / "lib.rs", append="pub use dialogs::data_gradient;")
inject(motion / "dialogs/gradient_editor.rs", [
    ("            label = label.with_clip_rect(Rect::from_min_max(", """
            let title_width = label.layout_no_wrap(tr(name).to_string(), theme::body(), color::TEXT).size().x;
            let gap = menu.left() - title.left() - title_width;
            let right = row.right() - menu.right();
            eprintln!("GRADIENT type={} gap={gap} button_right={} ramp_right={} ppp={}", tr(name), menu.right(), row.right(), ui.ctx().pixels_per_point());
            assert!(gap >= 8. && right >= -1.);
            label = label.with_clip_rect(Rect::from_min_max("""),
])
src = Path("apps/bae/src")
inject(src / "ui/workspace.rs", [
    ("    #[cfg(test)]\n    pub fn " + method, "    pub fn " + method)
    for method in ("workbench(&mut self)", "settings_dialog(&mut self)")
    if ("    #[cfg(test)]\n    pub fn " + method) in (src / "ui/workspace.rs").read_text(encoding="utf-8")
])
inject("crates/bae-ui/src/workbench/shortcuts/mod.rs", append="""
impl Workbench {
    pub fn choose_data_shortcuts(&mut self, commit: bool) {
        const NAME: &str = "data:org.example.data-keymap.studio";
        if commit {
            self.commit_shortcut_editor();
            assert_eq!(self.shortcuts_in_use("ae").preset.as_deref(), Some(NAME));
        } else {
            self.open_shortcut_editor();
            let editor = self.editor.session.as_mut().unwrap();
            assert!(editor.presets.contains(NAME));
            editor.choose_preset(NAME);
        }
    }
}
""")
inject(src / "shell/mod.rs", [
    ("""        self.show_storage_notice();
        let Some(view) = self.view.as_mut() else {""", """        self.show_storage_notice();
        let data_capture = std::env::var_os("DATA_ZOOM").is_some();
        let frame_index = DATA_PRESENT.load(std::sync::atomic::Ordering::Relaxed);
        static LAST_CALL:std::sync::atomic::AtomicUsize=std::sync::atomic::AtomicUsize::new(usize::MAX);
        if data_capture && LAST_CALL.swap(frame_index, std::sync::atomic::Ordering::Relaxed) != frame_index {
            self.show_data_example(frame_index);
        }
        let Some(view) = self.view.as_mut() else {"""),
    ("        let mut input = view.egui_state.take_egui_input(&view.window);", """
        let mut input = view.egui_state.take_egui_input(&view.window);
        if data_capture { view.window.request_redraw(); input.events.push(egui::Event::PointerGone); }"""),
    ("let screenshot_shapes = (!screenshots.is_empty()).then(|| output.shapes.clone());",
     "let screenshot_shapes = (data_capture || !screenshots.is_empty()).then(|| output.shapes.clone());"),
    ("                answer_screenshots(view, egui::ViewportId::ROOT, screenshots, image);", """
                if presented && data_capture {
                    eprintln!("PRESENTED {} {}x{} at {}", frame_index, width, height, ppp);
                    if matches!(frame_index, 5 | 11 | 17 | 23 | 29 | 35) {
                        save_presented(frame_index, &image);
                    }
                    DATA_PRESENT.fetch_add(1,std::sync::atomic::Ordering::Relaxed);
                    if frame_index == 35 { std::process::exit(0); }
                }
                if !screenshots.is_empty() {
                    answer_screenshots(view, egui::ViewportId::ROOT, screenshots, image);
                }""")
], Path(__file__).with_name("capture_data.rs").read_text(encoding="utf-8"))
