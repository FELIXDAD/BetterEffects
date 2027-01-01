//! Measure what epaint actually painted, including hinting and pixel snapping.
use super::*;
use crate::dialog;

fn ink(galley: &Galley, atlas: &egui::ColorImage, scale: f32, take: impl Fn(char) -> bool) -> f32 {
    let row = &galley.rows[0];
    let mut top = f32::INFINITY;
    let mut bottom = f32::NEG_INFINITY;
    for glyph in row.glyphs.iter().filter(|g| take(g.chr)) {
        let uv = glyph.uv_rect;
        if uv.min == uv.max {
            continue;
        }
        let vertex = row.visuals.mesh.vertices[glyph.first_vertex as usize];
        let origin = ((row.pos.y + vertex.pos.y) * scale).round();
        for y in uv.min[1]..uv.max[1] {
            if (uv.min[0]..uv.max[0]).any(|x| atlas[(x as usize, y as usize)].a() >= 64) {
                let y = origin + f32::from(y - uv.min[1]);
                top = top.min(y);
                bottom = bottom.max(y + 1.0);
            }
        }
    }
    assert!(top.is_finite(), "no ink in {}", galley.text());
    (top + bottom) * 0.5
}

#[test]
fn mixed_ui_text_and_single_line_controls_align_to_one_pixel() {
    let ctx = crate::testing::ctx_with_fonts();
    let mut failures = Vec::new();
    let scales: &[f32] = if cfg!(windows) {
        &[1.0, 1.25, 1.5, 2.0]
    } else {
        &[1.0, 2.0]
    };
    for &scale in scales {
        let mut input = egui::RawInput::default();
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(scale);
        let mut rows = Vec::new();
        let mut controls = Vec::new();
        let mut out = ctx.run_ui(input, |ui| {
            let bold = |size| bold(&ctx, size).unwrap_or_else(|| font(size));
            for (name, font, text) in [
                ("regular", body(), "H国中"),
                ("bold", bold(metrics::FONT_SIZE), "H国中"),
                ("title", dialog_title_font(&ctx, 14.4), "H国中"),
                ("update", bold(metrics::FONT_SIZE + 1.0), "BAE 已经准备好"),
                ("home button", bold(14.0), "BAE 新建文件"),
                ("home title", font(28.0), "欢迎使用 BAE"),
                ("large bold", bold(28.0), "欢迎使用 BAE"),
            ] {
                rows.push((
                    name,
                    ui.painter()
                        .layout_no_wrap(text.into(), font, Color32::WHITE),
                ));
            }
            controls = vec![
                (
                    "重启并更新",
                    dialog::pill(ui, "重启并更新", true, true).rect,
                ),
                ("稍后", dialog::pill(ui, "稍后", false, true).rect),
                ("合成", dialog::label_to(ui, 90.0, "合成").rect),
                (
                    "中文",
                    dialog::fixed_dropdown(ui, "test", "中文", 125.0).rect,
                ),
            ];
        });
        out.textures_delta.clear();
        let atlas = ctx.fonts(|f| f.image());
        let mut check = |name: &str, a: f32, b: f32| {
            let row = format!("{scale}x {name}: {a:.2} vs {b:.2} px");
            eprintln!("{row}");
            if (a - b).abs() > 1.0 {
                failures.push(row);
            }
        };
        for (name, galley) in rows {
            let latin = ink(&galley, &atlas, scale, |c| c.is_ascii_uppercase());
            let cjk = ink(&galley, &atlas, scale, |c| !c.is_ascii());
            check(name, latin, cjk);
        }
        for (name, rect) in controls {
            let text = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == name => Some(t),
                    _ => None,
                })
                .unwrap();
            let y = (text.pos.y * scale).round() + ink(&text.galley, &atlas, scale, |_| true);
            check(name, y, rect.center().y * scale);
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
