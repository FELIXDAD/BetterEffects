static DATA_PRESENT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

impl Shell {
    fn show_data_example(&mut self, n: usize) {
        const WORKSPACE: &str = "data:org.example.data-workspace.studio";
        const LANGUAGE: &str = "data:org.example.data-language.studio";
        self.workspace.dismiss_home();
        if n == 0 {
            let entries = bae_ui::data::installed();
            for entry in entries.iter() {
                eprintln!("Entry {} {}", entry.id, entry.name);
            }
            assert_eq!(entries.len(), 13);
            let zoom: f32 = std::env::var("DATA_ZOOM").unwrap().parse().unwrap();
            let view = self.view.as_mut().unwrap();
            view.egui_ctx.set_zoom_factor(zoom / view.window.scale_factor() as f32);
            let _ = view.window.request_inner_size(winit::dpi::PhysicalSize::new(1960u32, 1320u32));
            for inv in bae_ui_motion::demo::steps() {
                if let crate::document::Outcome::Failed(e) = self.document.run(&inv) {panic!("{e}");}
            }
            bae_ui_motion::demo::open(self.app.resources(), self.document.stage());
        }
        match n {
            6 => {
                let name = self.workspace.workspace_title(WORKSPACE).unwrap().to_string();
                let zh = std::env::var("BAE_LANG").unwrap().starts_with("zh");
                eprintln!("Workspace translation match: {}", name == if zh { "上下两栏" } else { "Two rows" });
                assert!(self.workspace.workbench().switch_workspace(WORKSPACE));
                eprintln!("Workspace selected: {name}");
            }
            12 => bae_ui_motion::data_gradient(self.app.resources(), true),
            18 => {
                bae_ui_motion::data_gradient(self.app.resources(), false);
                self.workspace.workbench().choose_data_shortcuts(false);
            }
            24 => {
                self.workspace.workbench().choose_data_shortcuts(true);
                self.workspace.show_settings(Some("appearance"));
            }
            30 => {
                let dialog = self.workspace.settings_dialog();
                dialog.set(bae_prefs::keys::LANGUAGE, LANGUAGE);
                assert_eq!(dialog.draft().str(bae_prefs::keys::LANGUAGE), LANGUAGE);
            }
            34 => {
                assert_eq!(bae_ui::tr("Window"), "Finestra");
                assert_eq!(bae_ui::tr("No translation for me"), "No translation for me");
                eprintln!("Language and fallback verified");
            }
            _ => {}
        }
    }
}

fn save_presented(n:usize,image:&egui::ColorImage) {
    let dir=std::path::PathBuf::from(std::env::var_os("CAPTURE_DIR").unwrap());
    let filename=dir.join(format!("frame-{n:03}.png"));
    let file=std::io::BufWriter::new(std::fs::File::create(filename).unwrap());
    let mut enc=png::Encoder::new(file,image.size[0] as u32,image.size[1] as u32);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::Fast);
    let mut out=enc.write_header().unwrap();
    let mut rgb=Vec::with_capacity(image.pixels.len()*3);
    for c in &image.pixels{rgb.extend([c.r(),c.g(),c.b()]);}
    out.write_image_data(&rgb).unwrap();
    out.finish().unwrap();
}
