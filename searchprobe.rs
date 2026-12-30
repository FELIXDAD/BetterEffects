
#[cfg(test)]
mod hevc_filter_check {
    use super::*;
    fn key(k: egui::Key) -> egui::Event {
        egui::Event::Key {
            key: k,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }


    #[test]
    fn hevc_search_uses_original_index() {
        let ctx = crate::testing::ctx_with_fonts();
        ctx.enable_accesskit();
        let selected = std::cell::Cell::new(0usize);
        let mut run = |events: Vec<egui::Event>| {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                window(ui.ctx(), Id::new("modal"), "Modal", |ui| {
                    let mut i = selected.get();
                    searchable_dropdown(
                        ui,
                        "post",
                        &mut i,
                        &[
                            Choice::Item("None"),
                            Choice::Separator,
                            Choice::Unavailable("H.265 unsupported", "Missing encoder"),
                            Choice::Item("H.265 (HEVC)"),
                        ],
                        200.0,
                    );
                    selected.set(i);
                });
            });
            out.textures_delta.clear();
            out
        };
        let press = |pos: Pos2, pressed: bool| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        // Where a widget labeled `label` was drawn in the last pass.
        let find = |out: &egui::FullOutput, label: &str| -> Option<Pos2> {
            let update = out.platform_output.accesskit_update.as_ref()?;
            update.nodes.iter().find_map(|(_, n)| {
                (n.label() == Some(label)).then(|| {
                    let b = n.bounds()?;
                    Some(pos2(
                        ((b.x0 + b.x1) / 2.0) as f32,
                        ((b.y0 + b.y1) / 2.0) as f32,
                    ))
                })?
            })
        };
        let click = |pos: Pos2, run: &mut dyn FnMut(Vec<egui::Event>) -> egui::FullOutput| {
            run(vec![egui::Event::PointerMoved(pos)]);
            run(vec![press(pos, true)]);
            run(vec![press(pos, false)]);
            run(Vec::new())
        };
        for _ in 0..3 {
            run(Vec::new());
        }
        click(pos2(780.0, 590.0), &mut run);
        let out = run(Vec::new());
        let field = find(&out, "None").expect("the dropdown");
        click(field, &mut run);
        let out = run(Vec::new());
        let filter = find(&out, "Search").unwrap();
        click(filter, &mut run);
        run(vec![egui::Event::Text("hevc".into())]);
        let out = run(Vec::new());
        assert!(find(&out, "H.265 unsupported").is_none());
        assert!(find(&out, "H.265 (HEVC)").is_some());
        run(vec![key(egui::Key::Enter)]);
        assert_eq!(selected.get(), 2);
    }
}
