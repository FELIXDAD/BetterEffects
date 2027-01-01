
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn skin_panel_uses_one_translucent_fill_and_restores_the_stock_interior() {
        let ctx = crate::testing::ctx_with_fonts();
        let area = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(128., 96.));
        let draw = || {
            let mut out = ctx.run_ui(Default::default(), |ui| {
                paint_panel(ui.painter(), area);
                ui.painter().rect_filled(area, 0.0, color::PANEL);
            });
            out.textures_delta.clear();
            out.shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Rect(r) if r.rect == area => {
                        Some((r.corner_radius.nw, r.fill.a()))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let mut style = crate::theme::skin_style();
        style.custom = true;
        style.shape.radius = Some(6);
        style.background.opacity = 0.8;
        apply(style, None, false);
        assert_eq!(draw(), [(6, 204)]);
        apply(crate::theme::skin_style(), None, false);
        assert_eq!(draw(), [(0, 255), (0, 255)]);
    }

}
