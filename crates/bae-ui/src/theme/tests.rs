//! Measure what epaint actually painted, including hinting and pixel snapping.
use super::*;
#[cfg(not(target_os = "linux"))]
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

#[cfg(target_os = "linux")]
#[test]
fn linux_mixed_labels_align_to_half_a_pixel() {
    if !system_ui_fonts().iter().any(|f| f.name == CJK_TEXT) {
        return;
    }
    let ctx = crate::testing::ctx_with_fonts();
    for scale in [1.0, 1.5] {
        let mut input = egui::RawInput::default();
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(scale);
        let mut rows = Vec::new();
        let mut out = ctx.run_ui(input, |ui| {
            let group = bold(&ctx, 12.5).unwrap_or_else(|| font(12.5));
            for (face, text) in [
                (body(), "内存和 CPU"),
                (body(), "用 QQ 扫这个码，或者点它。"),
                (body(), "群号：1141870662"),
                (group.clone(), "BAE 交流 1 群"),
                (group, "BAE 交流 2 群"),
            ] {
                let original = ui
                    .painter()
                    .layout_no_wrap(text.into(), face, Color32::WHITE);
                let label = mixed_label(&ctx, original.clone());
                assert_eq!(original.rect, label.rect);
                assert!(std::sync::Arc::ptr_eq(&label, &mixed_label(&ctx, original)));
                rows.push(label);
            }
        });
        out.textures_delta.clear();
        let atlas = ctx.fonts(|f| f.image());
        for label in rows {
            let latin = ink(&label, &atlas, scale, |c| c.is_ascii_alphanumeric());
            let han = ink(&label, &atlas, scale, |c| ('㐀'..='鿿').contains(&c));
            eprintln!(
                "{scale}x {}: Latin {latin:.1}, Han {han:.1} px",
                label.text()
            );
            assert!((latin - han).abs() <= 0.5, "{} at {scale}x", label.text());
        }
    }
}

#[cfg(not(target_os = "linux"))]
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
                (
                    "update version",
                    bold(metrics::FONT_SIZE + 1.0),
                    "BAE 0.2.18 已经准备好",
                ),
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

#[cfg(windows)]
#[test]
fn bold_title_and_buttons_ignore_fallback_line_metrics() {
    use skrifa::{
        FontRef, MetadataProvider, Tag,
        instance::{LocationRef, Size},
    };

    let mut faces = system_ui_fonts().to_vec();
    let i = faces.iter().position(|f| f.name == BOLD_CJK).unwrap();
    let original = faces[i];
    let font = FontRef::from_index(original.data, original.index).unwrap();
    let em = f32::from(
        font.metrics(Size::unscaled(), LocationRef::default())
            .units_per_em,
    );
    let mut failures = Vec::new();

    for (shift, gap) in [(0.15, 0.0), (-0.15, 0.0), (0.0, 0.2)] {
        let mut bytes = original.data.to_vec();
        // Keep the outlines intact. Move both signed extrema by the same
        // amount, or increase the leading. Patch both possible metric sources
        // and use the face's table offsets, including inside a collection.
        for (tag, start) in [(b"hhea", 4), (b"OS/2", 68)] {
            let table = font.table_data(Tag::new(tag)).unwrap().as_bytes();
            let base = table.as_ptr() as usize - original.data.as_ptr() as usize + start;
            for (j, change) in [shift, shift, gap].into_iter().enumerate() {
                let pos = base + j * 2;
                let old = i16::from_be_bytes([bytes[pos], bytes[pos + 1]]);
                let new = old + (change * em).round() as i16;
                bytes[pos..pos + 2].copy_from_slice(&new.to_be_bytes());
            }
        }
        let offset = ink_offset(&original, &bytes).unwrap();
        assert!((offset - original.y_offset_factor + shift - gap * 0.5).abs() < 1.0 / em);
        faces[i].y_offset_factor = offset;
        let mut defs = ui_fonts(&faces);
        std::sync::Arc::make_mut(defs.font_data.get_mut(BOLD_CJK).unwrap()).font = bytes.into();
        let ctx = Context::default();
        ctx.set_fonts(defs);
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let mut input = egui::RawInput::default();
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(scale);
            let mut out = ctx.run_ui(input, |ui| {
                let title = bold(&ctx, metrics::FONT_SIZE + 1.0).unwrap();
                ui.label(egui::RichText::new("BAE 0.2.17 已经准备好").font(title));
                dialog::pill(ui, "BAE 重启并更新", true, true);
                dialog::pill(ui, "BAE 稍后", false, true);
            });
            out.textures_delta.clear();
            let atlas = ctx.fonts(|f| f.image());
            let mut rows = 0;
            for clipped in out.shapes {
                if let egui::Shape::Text(t) = clipped.shape {
                    let latin = ink(&t.galley, &atlas, scale, |c| c.is_ascii_uppercase());
                    let cjk = ink(&t.galley, &atlas, scale, |c| !c.is_ascii());
                    let line = format!(
                        "shift {shift}, gap {gap}, {scale}x {}: {latin} vs {cjk} px",
                        t.galley.text()
                    );
                    eprintln!("{line}");
                    if (latin - cjk).abs() > 1.0 {
                        failures.push(line);
                    }
                    rows += 1;
                }
            }
            assert_eq!(rows, 3);
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[cfg(windows)]
#[test]
fn small_chinese_ui_text_has_even_physical_advances() {
    let ctx = crate::testing::ctx_with_fonts();
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let mut input = egui::RawInput::default();
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(scale);
        let mut out = ctx.run_ui(input, |ui| {
            for size in [9.25, metrics::FONT_SIZE, 12.5, 20.25] {
                for face in [font(size), bold(&ctx, size).unwrap()] {
                    let text = "检查更新保持热爱免费图层时间轴";
                    let galley =
                        ui.painter()
                            .layout_no_wrap(text.into(), face.clone(), Color32::WHITE);
                    let glyphs = &galley.rows[0].glyphs;
                    let em = size * scale;
                    let snapped = em < 20.0 && scale < 2.0;
                    let expected = if snapped { em.round() } else { em };
                    let single = ui.fonts_mut(|f| f.glyph_width(&face, '图')) * scale;
                    assert!(
                        (single - expected).abs() < 0.001,
                        "{face:?} at {scale}x: {single} vs {expected}"
                    );
                    if snapped {
                        let mixed = "爱学习的LLLL　保持热爱　免费　件系查，图层。合成";
                        let layout = || {
                            ui.painter()
                                .layout_no_wrap(mixed.into(), face.clone(), Color32::WHITE)
                        };
                        let row = layout();
                        let count = ui.fonts(|f| f.num_galleys_in_cache());
                        assert!(std::sync::Arc::ptr_eq(&row, &layout()));
                        assert_eq!(ui.fonts(|f| f.num_galleys_in_cache()), count);
                        for pair in row.rows[0].glyphs.windows(2) {
                            if !pair[0].chr.is_ascii() && !pair[1].chr.is_ascii() {
                                let dx = ((pair[1].pos.x - pair[0].pos.x) * scale).round();
                                assert_eq!(
                                    dx, expected,
                                    "{face:?} at {scale}x: {} to {}",
                                    pair[0].chr, pair[1].chr
                                );
                            }
                        }
                    }
                    for pair in glyphs.windows(2) {
                        let advance = pair[0].advance_width * scale;
                        assert!(
                            (advance - expected).abs() < 0.001,
                            "{face:?} at {scale}x: {advance}"
                        );
                        if snapped {
                            let delta = (pair[1].pos.x - pair[0].pos.x) * scale;
                            assert!(
                                (delta - expected).abs() < 0.001,
                                "{face:?} at {scale}x: {delta}"
                            );
                        }
                    }
                }
            }
        });
        out.textures_delta.clear();
    }
}
