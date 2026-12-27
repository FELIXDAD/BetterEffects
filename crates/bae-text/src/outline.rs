//! Glyph outlines as kurbo paths in layer space: what the CPU renderer fills,
//! what Advanced 3D extrudes and what Layer ▸ Create ▸ Create Shapes / Masks
//! from Text turn into shape paths and masks (AE-TXT-077/078). No GPU needed.

use std::ops::Range;

use bae_anim::EvaluatedLayer;
use bae_vector::variable_stroke::smallest_contour;
use kurbo::{Affine, BezPath, Diagonal2, Join};

use crate::fonts::FontSystem;
use crate::layout::{GlyphRun, TextLayout, TextPaint};

/// Layer-space outlines of a run's glyphs (`None` for glyphs without one),
/// with faux italic shear and faux bold expansion applied; animator transforms
/// are not (they are per character, see [`char_outlines`]).
pub fn glyph_outlines(run: &GlyphRun) -> Vec<Option<BezPath>> {
    use skrifa::MetadataProvider;
    use skrifa::instance::{LocationRef, NormalizedCoord as Coord, Size};
    use skrifa::outline::DrawSettings;

    let Ok(font) = skrifa::FontRef::from_index(run.font.data.as_ref(), run.font.index) else {
        return vec![None; run.glyphs.len()];
    };
    let coords: Vec<Coord> = run
        .normalized_coords
        .iter()
        .map(|b| Coord::from_bits(*b))
        .collect();
    let outlines = font.outline_glyphs();
    let skew = f64::from(run.skew_degrees).to_radians().tan();
    // Font outlines are y up; layer space is y down. Shear leans right.
    let shape = Affine::new([1.0, 0.0, -skew, 1.0, 0.0, 0.0]) * Affine::FLIP_Y;
    run.glyphs
        .iter()
        .map(|g| {
            let outline = outlines.get(skrifa::GlyphId::new(g.id))?;
            let mut pen = KurboPen(BezPath::new());
            outline
                .draw(
                    DrawSettings::unhinted(Size::new(run.font_size), LocationRef::new(&coords)),
                    &mut pen,
                )
                .ok()?;
            if pen.0.is_empty() {
                return None;
            }
            let mut path = shape * pen.0;
            if run.embolden > 0.0 {
                let e = f64::from(run.embolden);
                path = kurbo::expand_path(&path, Diagonal2::new(e, e), Join::Miter, 4.0, 0.01);
            }
            Some(Affine::translate((f64::from(g.x), f64::from(g.y))) * run.basis * path)
        })
        .collect()
}

/// `run` with one glyph only.
pub(crate) fn run_of(run: &GlyphRun, glyph: crate::layout::PositionedGlyph) -> GlyphRun {
    GlyphRun {
        font: run.font.clone(),
        normalized_coords: run.normalized_coords.clone(),
        glyphs: vec![glyph],
        ..*run
    }
}

/// Whether a stroke of `width` is wider than one of the glyph's contours is
/// long (a dot, the hole of an o), give or take: animated text asks for every
/// glyph of every frame, so each one is worked out once.
pub(crate) fn wider_than_a_contour(run: &GlyphRun, glyph: u32, width: f64) -> bool {
    /// By font, face and variation, the glyphs' smallest contours in ems.
    type Smallest = rustc_hash::FxHashMap<(u64, u32, Vec<i16>), rustc_hash::FxHashMap<u32, f64>>;
    thread_local! {
        static SMALLEST: std::cell::RefCell<Smallest> = Default::default();
    }
    let size = f64::from(run.font_size);
    if width <= 0.0 || size <= 0.0 {
        return false;
    }
    let ems = SMALLEST.with_borrow_mut(|fonts| {
        if fonts.len() > 256 {
            fonts.clear();
        }
        let key = (
            run.font.data.id(),
            run.font.index,
            run.normalized_coords.clone(),
        );
        *fonts
            .entry(key)
            .or_default()
            .entry(glyph)
            .or_insert_with(|| {
                let plain = GlyphRun {
                    font_size: 1000.0,
                    basis: Affine::IDENTITY,
                    embolden: 0.0,
                    skew_degrees: 0.0,
                    ..run_of(
                        run,
                        crate::layout::PositionedGlyph {
                            id: glyph,
                            x: 0.0,
                            y: 0.0,
                            char_index: 0,
                        },
                    )
                };
                let path = glyph_outlines(&plain).pop().flatten();
                let smallest = path.and_then(|p| smallest_contour(&p));
                smallest.map_or(f64::INFINITY, |n| n / 1000.0)
            })
    });
    let [a, b, c, d, ..] = run.basis.as_coeffs();
    let scale = a.hypot(b).min(c.hypot(d));
    width >= ems * size * scale - 2.0 * f64::from(run.embolden)
}

/// Collects a skrifa outline into a kurbo path.
struct KurboPen(BezPath);

impl skrifa::outline::OutlinePen for KurboPen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to((f64::from(x), f64::from(y)));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to((f64::from(x), f64::from(y)));
    }

    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.0.quad_to(
            (f64::from(cx0), f64::from(cy0)),
            (f64::from(x), f64::from(y)),
        );
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.0.curve_to(
            (f64::from(cx0), f64::from(cy0)),
            (f64::from(cx1), f64::from(cy1)),
            (f64::from(x), f64::from(y)),
        );
    }

    fn close(&mut self) {
        self.0.close_path();
    }
}

/// The ink of one character (AE-TXT-012 "character"), as Create Shapes from
/// Text turns it into a shape group.
#[derive(Clone, Debug, PartialEq)]
pub struct CharOutline {
    /// Index into [`TextLayout::chars`].
    pub char_index: usize,
    /// Char indices (Unicode scalar values) into `TextDocument.text`.
    pub source: Range<usize>,
    /// Every contour of the character's glyphs in layer pixels, one sub-path
    /// per contour in font order, animator transforms applied; in AE's direction
    /// ([`as_in_ae`]).
    pub path: BezPath,
    /// Fill and stroke as drawn at this time (animator colours included).
    pub paint: TextPaint,
}

/// Whether the run's font has TrueType outlines (`glyf`), not PostScript ones.
fn is_true_type(run: &GlyphRun) -> bool {
    use skrifa::MetadataProvider;
    use skrifa::outline::OutlineGlyphFormat;
    skrifa::FontRef::from_index(run.font.data.as_ref(), run.font.index)
        .is_ok_and(|f| f.outline_glyphs().format() == Some(OutlineGlyphFormat::Glyf))
}

/// A glyph's contours as AE 26.2.1 gives them (Create Shapes from Text, a plug-in's
/// text outlines): those of TrueType fonts the other way round, from their last point
/// to their first, so that all fonts turn alike; without a contour of one point only.
/// Where Trim Paths begins depends on it.
fn as_in_ae(path: BezPath, true_type: bool) -> BezPath {
    use kurbo::PathEl;
    let path = if true_type {
        path.reverse_subpaths()
    } else {
        path
    };
    let (mut out, mut begin) = (BezPath::new(), None);
    for &element in path.elements() {
        match element {
            PathEl::MoveTo(_) => begin = Some(element),
            // (A point alone: nothing was drawn from it.)
            PathEl::ClosePath if begin.is_some() => {}
            _ => {
                out.extend(begin.take());
                out.push(element);
            }
        }
    }
    out
}

/// The drawn characters of `layout` in text order, each with its contours;
/// characters without ink (spaces, line breaks, empty glyphs) are left out.
pub fn char_outlines(layout: &TextLayout) -> Vec<CharOutline> {
    let mut out: Vec<CharOutline> = Vec::new();
    for run in &layout.runs {
        let true_type = is_true_type(run);
        for (g, path) in run.glyphs.iter().zip(glyph_outlines(run)) {
            let Some(path) = path else {
                continue;
            };
            let Some(c) = layout.chars.get(g.char_index) else {
                continue;
            };
            let style = layout.styles.get(g.char_index);
            let path = style.map_or(Affine::IDENTITY, |s| s.transform) * as_in_ae(path, true_type);
            match out.iter_mut().find(|o| o.char_index == g.char_index) {
                Some(o) => o.path.extend(path),
                None => out.push(CharOutline {
                    char_index: g.char_index,
                    source: c.source.clone(),
                    path,
                    paint: style.map_or(c.paint, |s| s.paint),
                }),
            }
        }
    }
    out.sort_by_key(|o| (o.source.start, o.char_index));
    out
}

/// The layout of an evaluated text layer as it is drawn at that time: Source
/// Text, animators and Path Options (an empty layout for other layers).
pub fn layout_layer(fonts: &mut FontSystem, layer: &EvaluatedLayer) -> TextLayout {
    let Some(doc) = &layer.text else {
        return TextLayout::empty(TextPaint::NONE);
    };
    let path = layer.text_path.as_ref().and_then(|options| {
        let mask = layer.masks.iter().find(|m| m.path == options.mask)?;
        Some((&mask.shape, options))
    });
    let mut layout = layout_source(
        fonts,
        &bae_anim::SourceText {
            doc,
            animators: &layer.text_animators,
            anchor: layer.text_anchor,
            path,
        },
    );
    layout.fill_and_stroke = layer.text_fill_and_stroke;
    layout.blend = layer
        .text_character_blend
        .as_deref()
        .filter(|_| !layer.switches.per_char_3d)
        .and_then(bae_vector::BlendMode::from_token)
        .unwrap_or_default();
    layout
}

/// The layout of a layer's text with its animators and Path Options.
pub(crate) fn layout_source(fonts: &mut FontSystem, text: &bae_anim::SourceText<'_>) -> TextLayout {
    // Force Alignment spreads the characters from the start of the path: an
    // animator's Tracking goes on from there too, whatever the paragraph's
    // alignment (AE 26.2.1).
    let forced = text
        .path
        .is_some_and(|(_, options)| options.force_alignment);
    let left = (forced && text.doc.box_size.is_none()).then(|| {
        let mut doc = text.doc.clone();
        doc.paragraph.justification = "left".into();
        for run in &mut doc.paragraphs {
            run.style.justification = "left".into();
        }
        doc
    });
    let doc = left.as_ref().unwrap_or(text.doc);
    let mut layout = crate::animator::layout_anchored(fonts, doc, text.animators, text.anchor);
    // Text on a path (AE: Path Options with a mask chosen).
    if let Some((path, options)) = text.path {
        let justification = &text.doc.paragraph.justification;
        if text.animators.is_empty() {
            crate::animator::note_kerning(fonts, text.doc, &mut layout);
        }
        let grouping = match text.anchor.grouping {
            bae_model::AnchorGrouping::Character => text.anchor.alignment.map(|v| v / 100.),
            _ => [0.; 2],
        };
        crate::path::place_on_path(&mut layout, path, options, justification, grouping);
    }
    layout
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "io i": one group per inked character in text order; the space has
    /// none; "i" and "o" have two contours each.
    #[test]
    fn characters_keep_their_contours_in_text_order() {
        let mut fonts = FontSystem::new();
        let doc = bae_model::TextDocument::new("io i", "ArialMT", 100.0);
        let layout = crate::layout_text(&mut fonts, &doc);
        if layout.runs.is_empty() {
            return; // no font here
        }
        let chars = char_outlines(&layout);
        let sources: Vec<_> = chars.iter().map(|c| c.source.clone()).collect();
        assert_eq!(sources, vec![0..1, 1..2, 3..4]);
        for c in &chars {
            assert_eq!(bae_vector::path::subpath_count(&c.path), 2, "{c:?}");
        }
        // The second "i" sits further right than the first.
        let x = |c: &CharOutline| kurbo::Shape::bounding_box(&c.path).x0;
        assert!(x(&chars[2]) > x(&chars[1]) && x(&chars[1]) > x(&chars[0]));
    }

    /// Contours turn as in AE 26.2.1: a TrueType font's from their last point to
    /// their first, a PostScript one's as they are; one of a point alone is none.
    #[test]
    fn contours_turn_as_in_ae() {
        let square = "M0 0 L10 0 L10 10 L0 10 Z M5 5 Z M20 0 C22 0 24 2 24 4 L20 4 Z";
        let square = BezPath::from_svg(square).unwrap();
        let turned = as_in_ae(square.clone(), true);
        let as_text = "M0 10 L10 10 L10 0 L0 0 Z M20 4 L24 4 C24 2 22 0 20 0 Z";
        assert_eq!(turned, BezPath::from_svg(as_text).unwrap());
        let kept = as_in_ae(square, false);
        let as_text = "M0 0 L10 0 L10 10 L0 10 Z M20 0 C22 0 24 2 24 4 L20 4 Z";
        assert_eq!(kept, BezPath::from_svg(as_text).unwrap());
    }

    /// Six bars on a circle with Force Alignment and an animator's Tracking of
    /// 100: where AE 26.2.1 has them, in degrees from the top, whether the
    /// paragraph is aligned left or centered.
    #[test]
    fn forced_text_is_spread_from_the_start_of_the_path() {
        use bae_model::{PrimPath, PrimType, Value};
        let mut fonts = FontSystem::new();
        let animator = bae_anim::EvaluatedPrim {
            path: PrimPath::new("/a").unwrap(),
            prim_type: Some(PrimType::TEXT_ANIMATOR),
            attrs: [("animator:tracking".to_owned(), Value::Float(100.0))]
                .into_iter()
                .collect(),
            children: Vec::new().into(),
        };
        let (r, k) = (180.0, 180.0 * 0.5523);
        let circle = bae_model::BezierPath {
            vertices: vec![[0.0, -r], [-r, 0.0], [0.0, r], [r, 0.0]],
            in_tangents: vec![[k, 0.0], [0.0, -k], [-k, 0.0], [0.0, k]],
            out_tangents: vec![[-k, 0.0], [0.0, k], [k, 0.0], [0.0, -k]],
            closed: true,
            feather: vec![],
        };
        let options = bae_anim::TextPathOptions {
            mask: PrimPath::new("/m").unwrap(),
            reverse: false,
            perpendicular: true,
            force_alignment: true,
            first_margin: 0.0,
            last_margin: 0.0,
        };
        for justification in ["left", "center", "right"] {
            let mut doc = bae_model::TextDocument::new("||||||", "ArialMT", 60.0);
            doc.paragraph.justification = justification.into();
            let layout = layout_source(
                &mut fonts,
                &bae_anim::SourceText {
                    doc: &doc,
                    animators: std::slice::from_ref(&animator),
                    anchor: Default::default(),
                    path: Some((&circle, &options)),
                },
            );
            if layout.is_empty() {
                return; // no font here
            }
            let mut at: Vec<f64> = char_outlines(&layout)
                .iter()
                .map(|c| kurbo::Shape::bounding_box(&c.path).center())
                .map(|c| (-c.x).atan2(-c.y).to_degrees().rem_euclid(360.0))
                .collect();
            at.sort_by(f64::total_cmp);
            let ae = [0.7, 54.9, 104.3, 158.4, 207.8, 311.3];
            let near = at.iter().zip(ae).all(|(a, b)| (a - b).abs() < 0.6);
            assert!(at.len() == 6 && near, "{justification}: {at:?}, AE {ae:?}");
        }
    }
}
