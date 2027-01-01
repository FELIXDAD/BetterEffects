
#[test]
fn skin_viewer_keeps_an_opaque_neutral_surround_and_restores_classic() {
    register(&mut bae_app::AppBuilder::new());
    let ctx = bae_ui::testing::ctx_with_fonts();
    let area = Rect::from_min_size(Pos2::ZERO, vec2(120., 96.));
    let gray = Color32::from_gray(29);
    let draw = || {
        let mut out = ctx.run_ui(Default::default(), |ui| {
            ui.painter().rect_filled(area, 0.0, gray);
        });
        out.textures_delta.clear();
        out
    };
    let mut style = theme::skin_style();
    style.custom = true;
    style.background.opacity = 0.8;
    theme::with_skin_style(style, || {
        let out = draw();
        assert!(out.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Mesh(mesh) if mesh.calc_bounds() == area
                && mesh.texture_id == theme::true_color_texture(&ctx)
                && mesh.vertices.iter().all(|v| v.color == gray))));
    });
    assert!(draw().shapes.iter().any(|s| matches!(&s.shape,
        egui::Shape::Rect(r) if r.rect == area && r.fill == gray)));
}

