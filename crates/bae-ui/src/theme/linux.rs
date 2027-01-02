//! Match Latin capitals and digits to Han text in fixed, single-line UI labels.
//! Pixel snapping and hinting can move their ink in opposite directions at
//! 100% and 150%. A Q also has a different ink centre from an H.

use std::sync::{Arc, Weak};

use egui::{ColorImage, Context, Galley, Id};

#[derive(Clone)]
struct Aligned {
    source: Weak<Galley>,
    label: Arc<Galley>,
}

/// Only for a fixed set of labels. Keep the result as long as egui reuses
/// the layout. Never change egui's shared galley or the text's hit area.
pub fn mixed_label(ctx: &Context, label: Arc<Galley>) -> Arc<Galley> {
    let text = label.text();
    if label.rows.len() != 1
        || !text
            .bytes()
            .any(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        || !text.chars().any(is_han)
    {
        return label;
    }
    let id = Id::new(("bae.mixed_label", text));
    if let Some(hit) = ctx.data(|d| d.get_temp::<Aligned>(id))
        && hit.source.as_ptr() == Arc::as_ptr(&label)
    {
        return hit.label;
    }

    let source = Arc::downgrade(&label);
    let scale = label.pixels_per_point;
    let atlas = ctx.fonts(|f| f.image());
    let han = centre(&label, &atlas, is_han);
    let latin = centre(&label, &atlas, |c| {
        c.is_ascii_uppercase() || c.is_ascii_digit()
    });
    let mut label = label;
    if let Some((han, latin)) = han.zip(latin)
        && (han - latin).abs() > 0.5
    {
        // Move whole pixels. Preserve each Latin run's common baseline.
        let dy = (han - latin).trunc().clamp(-2.0, 2.0) / scale;
        let galley = Arc::make_mut(&mut label);
        let placed = &mut galley.rows[0];
        let row = Arc::make_mut(&mut placed.row);
        let mesh = &mut row.visuals.mesh;
        for glyph in &row.glyphs {
            if glyph.chr.is_ascii() && !glyph.uv_rect.is_nothing() {
                let first = glyph.first_vertex as usize;
                for v in &mut mesh.vertices[first..first + 4] {
                    v.pos.y += dy;
                }
            }
        }
        row.visuals.mesh_bounds = mesh.calc_bounds();
        galley.mesh_bounds = row.visuals.mesh_bounds.translate(placed.pos.to_vec2());
    }
    ctx.data_mut(|d| {
        d.insert_temp(
            id,
            Aligned {
                source,
                label: label.clone(),
            },
        )
    });
    label
}

fn is_han(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{9fff}')
}

fn centre(label: &Galley, atlas: &ColorImage, take: impl Fn(char) -> bool) -> Option<f32> {
    let row = &label.rows[0];
    let mut top = f32::INFINITY;
    let mut bottom = f32::NEG_INFINITY;
    for glyph in row.glyphs.iter().filter(|g| take(g.chr)) {
        let uv = glyph.uv_rect;
        if uv.is_nothing() {
            continue;
        }
        let vertex = row.visuals.mesh.vertices[glyph.first_vertex as usize];
        let origin = (vertex.pos.y * label.pixels_per_point).round();
        let ink =
            |&y: &u16| (uv.min[0]..uv.max[0]).any(|x| atlas[(x as usize, y as usize)].a() >= 64);
        let rows = uv.min[1]..uv.max[1];
        if let Some(first) = rows.clone().find(ink) {
            let last = rows.rev().find(ink).unwrap_or(first);
            top = top.min(origin + f32::from(first - uv.min[1]));
            bottom = bottom.max(origin + f32::from(last - uv.min[1]) + 1.0);
        }
    }
    top.is_finite().then_some((top + bottom) * 0.5)
}
