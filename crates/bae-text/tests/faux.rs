//! Faux Bold and Faux Italic, on what After Effects 26.2.1 draws them and on what not.

use bae_model::TextDocument;
use bae_text::{FontMatch, FontSystem, layout_text, render::preview_image};

/// Faux Bold and Faux Italic as After Effects 26.2.1 draws them: on an installed font without axes, not
/// on what is drawn for a missing one, whose box is that of the text without them. The stroke stays and
/// so do the document's ticks.
#[test]
fn a_missing_font_gets_no_faux_styles() {
    let mut fonts = FontSystem::without_system_fonts();
    let faces = fonts.register_font_data(include_bytes!("fonts/mixed.ttc").to_vec());
    let installed = faces[0].postscript_name.clone();
    let missing = "BAEFixtureMissing-Regular";
    let mut of = |font: &str, faux: bool, second: Option<&str>| {
        let mut doc = TextDocument::new("AA\u{4e2d}", font, 48.);
        (doc.style.faux_bold, doc.style.faux_italic) = (faux, faux);
        doc.style.stroke_color = Some([1.; 4]);
        doc.style.stroke_width = 3.;
        if let Some(second) = second {
            doc.edit_styles(1..3, |s| s.font = second.into());
        }
        let before = doc.clone();
        let layout = layout_text(&mut fonts, &doc);
        assert_eq!(doc, before);
        layout
    };
    let faux = |layout: &bae_text::TextLayout| -> Vec<bool> {
        let mut drawn = vec![false; 3];
        for run in &layout.runs {
            assert_eq!(run.embolden != 0., run.skew_degrees != 0.);
            for glyph in &run.glyphs {
                drawn[glyph.char_index] = run.embolden != 0.;
            }
        }
        drawn
    };
    let plain = of(missing, false, None);
    let ticked = of(missing, true, None);
    assert_eq!(faux(&ticked), [false; 3]);
    assert_eq!(ticked.source_rect(), plain.source_rect());
    assert_eq!(faux(&of(&installed, true, None)), [true; 3]);
    let both = of(missing, true, Some(&installed));
    assert_eq!(faux(&both), [false, true, true]);
    let both = of(&installed, true, Some(missing));
    assert_eq!(faux(&both), [true, false, false]);
}

/// A variable font (Skia, on macOS) gets none either, and the Chinese it lacks, from a font without
/// axes, does.
#[test]
fn a_variable_font_gets_no_faux_styles() {
    let mut fonts = FontSystem::new();
    if fonts.resolve("Skia-Regular") == FontMatch::Missing {
        return;
    }
    let mut doc = TextDocument::new("A\u{5b57}\u{5b57}B", "Skia-Regular", 200.);
    (doc.style.faux_bold, doc.style.faux_italic) = (true, true);
    let layout = layout_text(&mut fonts, &doc);
    let mut drawn = [false; 4];
    for run in &layout.runs {
        for glyph in &run.glyphs {
            drawn[glyph.char_index] = run.embolden != 0. && run.skew_degrees != 0.;
        }
    }
    assert_eq!(drawn, [false, true, true, false]);
}

/// How much of the picture `doc` covers, in pixels.
fn ink(fonts: &mut FontSystem, doc: &TextDocument) -> f64 {
    let (_, image) = preview_image(&layout_text(fonts, doc), 1.).unwrap();
    let pixels = image.data_as_u8_slice().as_chunks::<4>().0.iter();
    pixels.map(|p| f64::from(p[3])).sum::<f64>() / 255.
}

/// Faux Bold thickens the fill, not the stroke: that is drawn round the character as its font has it. A
/// stroke wide enough to cover both looks the same with it and without.
#[test]
fn a_stroke_is_not_made_bold() {
    let mut fonts = FontSystem::without_system_fonts();
    let faces = fonts.register_font_data(include_bytes!("fonts/outlines.ttf").to_vec());
    let font = faces[0].postscript_name.clone();
    let mut of = |bold: bool, fill: bool, stroke: f64| {
        let mut doc = TextDocument::new("A", font.clone(), 400.);
        doc.style.faux_bold = bold;
        doc.style.fill_color[3] = f64::from(u8::from(fill));
        doc.style.stroke_color = (stroke > 0.).then_some([1., 0., 0., 1.]);
        doc.style.stroke_width = stroke;
        ink(&mut fonts, &doc)
    };
    assert!(of(true, true, 0.) > of(false, true, 0.) * 1.05);
    // (Large: a bold character stands a part of a pixel further on, its edges are not covered alike.)
    for width in [16., 48.] {
        let (bold, plain) = (of(true, false, width), of(false, false, width));
        assert!((bold / plain - 1.).abs() < 0.01, "{width}: {bold} {plain}");
    }
    let (bold, plain) = (of(true, true, 48.), of(false, true, 48.));
    assert!((bold / plain - 1.).abs() < 0.01, "{bold} {plain}");
}

/// As much as After Effects 26.2.1 draws (`saveFrameToPng`, 80 px): the stroke alone, and the fill with a
/// stroke under it.
#[test]
fn a_bold_stroke_covers_as_much_as_in_after_effects() {
    let mut fonts = FontSystem::new();
    for (font, text, width, alone, with_fill) in [
        ("ArialMT", "HIlb", 4., 3385., 4538.),
        ("ArialMT", "HIlb", 12., 8239., 8239.),
        ("STHeitiSC-Medium", "\u{6c38}\u{5b57}", 4., 4221., 5353.),
        ("STHeitiSC-Medium", "\u{6c38}\u{5b57}", 12., 9295., 9295.),
    ] {
        if fonts.resolve(font) == FontMatch::Missing {
            continue;
        }
        for (fill, ae) in [(0., alone), (1., with_fill)] {
            let mut doc = TextDocument::new(text, font, 80.);
            doc.style.faux_bold = true;
            doc.style.fill_color[3] = fill;
            doc.style.stroke_color = Some([1., 0., 0., 1.]);
            doc.style.stroke_width = width;
            let ours = ink(&mut fonts, &doc);
            assert!(
                (ours / ae - 1.).abs() < 0.02,
                "{font} {width} {fill}: {ours}, not {ae}"
            );
        }
    }
}
