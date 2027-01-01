static REVIEW_FRAME: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
const SAMPLE_FRAMES: usize = 10;
const REVIEW_SIZE: [u32; 2] = [1200, 820];

impl Shell {
    fn review_prepare(&mut self, scene: &str, first: bool) {
        if first {
            use bae_ui_motion::tools::extensions::{Guide, Replacement};
            for inv in bae_ui_motion::demo::steps() {
                if let crate::document::Outcome::Failed(err) = self.document.run(&inv) {
                    panic!("{err}");
                }
            }
            bae_ui_motion::demo::open(self.app.resources(), self.document.stage());
            let zh = bae_ui::i18n::lang() == bae_ui::Lang::Zh;
            let name = if zh { "B 样条钢笔" } else { "B-Spline Pen" };
            let pen = Replacement {
                name: name.into(),
                command: Arc::new(bae_motion::tool_path::Pen::new(
                    "studio.review",
                    "spline",
                    false,
                )),
                code: Arc::new(
                    bae_script::tool::prepare("export function onEvent() {return {};}").unwrap(),
                ),
            };
            let guides = if zh {
                ["三分线和黄金比例", "竖屏安全框"]
            } else {
                ["Thirds and Golden Ratio", "Vertical Safe Area"]
            };
            let commands = self.app.registry::<dyn bae_model::DynCommand>();
            let tools = self.app.resource::<bae_ui_motion::SharedTools>().unwrap();
            tools.lock().install_extensions(
                "studio.review",
                std::iter::once(pen),
                guides.into_iter().map(|name| Guide {
                    name: name.into(),
                    draw: vec![],
                    enabled: false,
                }),
                &commands,
            );
        }
        self.workspace.review_start(scene);
        bae_ui_collab::review_dialog(self.app.resources(), scene);
    }
}

fn review_input(
    ctx: &egui::Context,
    input: &mut egui::RawInput,
    scene: &'static str,
    frame: usize,
    scale: f32,
) {
    let step = frame % SAMPLE_FRAMES;
    ctx.request_repaint();
    input.time = Some(0.08 * frame as f64);
    input.focused = true;
    input.events.clear();
    let size = egui::vec2(REVIEW_SIZE[0] as f32, REVIEW_SIZE[1] as f32);
    input.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size));
    let viewport = input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
    viewport.native_pixels_per_point = Some(scale);
    viewport.inner_rect = input.screen_rect;
    viewport.monitor_size = Some(size);
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("review-scene"), scene));
    if scene == "join" && step == 4 {
        for pressed in [true, false] {
            input.events.push(egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: Some(egui::Key::Enter),
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            });
        }
    }
    if step == 0 {
        if ctx.input(|i| i.pointer.primary_down()) {
            input.events.push(egui::Event::PointerButton {
                pos: egui::pos2(1., 1.),
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            });
        }
        egui::Popup::close_all(ctx);
        input.events.push(egui::Event::PointerGone);
    }
    let pen = scene == "pen";
    if pen || scene == "guides" {
        let at = ctx.data(|d| d.get_temp::<egui::Pos2>(egui::Id::new(("review-target", scene))));
        if let Some(pos) = at {
            if step >= 1 {
                input.events.push(egui::Event::PointerMoved(pos));
            }
            if step == 2 || (!pen && step == 3) {
                input.events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: step == 2,
                    modifiers: Default::default(),
                });
            }
            if step == 9 {
                eprintln!("REVIEW target {scene} {pos:?}");
            }
        }
    }
}

fn review_save(scene: &str, image: &egui::ColorImage) {
    let dir = std::path::PathBuf::from(std::env::var_os("CAPTURE_DIR").unwrap());
    let filename = dir.join(format!("{scene}.png"));
    let file = std::io::BufWriter::new(std::fs::File::create(filename).unwrap());
    let mut enc = png::Encoder::new(file, image.size[0] as u32, image.size[1] as u32);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::Fast);
    let mut out = enc.write_header().unwrap();
    let mut rgb = Vec::with_capacity(image.pixels.len() * 3);
    for c in &image.pixels {
        rgb.extend([c.r(), c.g(), c.b()]);
    }
    out.write_image_data(&rgb).unwrap();
    out.finish().unwrap();
}

fn review_geometry(
    scene: &str,
    scale: f32,
    shapes: &[egui::epaint::ClippedShape],
    ctx: &egui::Context,
) {
    use std::fmt::Write as _;
    let dir = std::path::PathBuf::from(std::env::var_os("CAPTURE_DIR").unwrap());
    let mut s = String::new();
    if let Some((title, rect)) =
        ctx.data_mut(|d| { let key=egui::Id::new("review-window"); let saved=d.get_temp::<(String, egui::Rect)>(key); d.remove::<(String, egui::Rect)>(key); saved })
    {
        let _ = writeln!(
            s,
            "window {} {} {} {} {title}",
            rect.left(),
            rect.top(),
            rect.right(),
            rect.bottom()
        );
    }
    if matches!(scene, "skin" | "motion")
        && let Some(rect) = ctx.memory(|m| m.area_rect(egui::Id::new("bae-skin-picker")))
    {
        let _ = writeln!(
            s,
            "window {} {} {} {} {scene}",
            rect.left(),
            rect.top(),
            rect.right(),
            rect.bottom()
        );
    }
    fn visit(shape: &egui::Shape, c: egui::Rect, scale: f32, s: &mut String) {
        match shape {
            egui::Shape::Text(t) => {
                let r = t.galley.rect.translate(t.pos.to_vec2());
                let _ = writeln!(
                    s,
                    "text {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} {}",
                    r.left() * scale,
                    r.top() * scale,
                    r.right() * scale,
                    r.bottom() * scale,
                    c.left() * scale,
                    c.top() * scale,
                    c.right() * scale,
                    c.bottom() * scale,
                    t.galley.text().replace('\n', " ")
                );
            }
            egui::Shape::Vec(list) => {
                for child in list {
                    visit(child, c, scale, s);
                }
            }
            _ => {}
        }
    }
    for item in shapes {
        visit(&item.shape, item.clip_rect, scale, &mut s);
    }
    std::fs::write(dir.join(format!("{scene}.txt")), s).unwrap();
}
