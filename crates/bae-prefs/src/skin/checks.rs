//! Legibility of resolved colors, including those omitted by the author.
use super::ResolvedSkin;

fn to_linear(v: u8) -> f32 {
    let v = f32::from(v) / 255.0;
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// Relative luminance (WCAG 2).
pub fn luminance(c: [u8; 3]) -> f32 {
    0.2126 * to_linear(c[0]) + 0.7152 * to_linear(c[1]) + 0.0722 * to_linear(c[2])
}

/// WCAG 2 contrast ratio of two opaque colors (1–21; AA body text needs 4.5).
pub fn contrast(a: [u8; 3], b: [u8; 3]) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// OKLab (L, a, b) of an sRGB color.
pub fn oklab(c: [u8; 3]) -> (f32, f32, f32) {
    let (r, g, b) = (to_linear(c[0]), to_linear(c[1]), to_linear(c[2]));
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    (
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    )
}

/// OKLab distance (about 0.02 is a just-noticeable difference).
pub fn difference(a: [u8; 3], b: [u8; 3]) -> f32 {
    let (a, b) = (oklab(a), oklab(b));
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2) + (a.2 - b.2).powi(2)).sqrt()
}

fn mix(bg: [u8; 3], fg: [u8; 3], amount: f32) -> [u8; 3] {
    std::array::from_fn(|i| {
        let v = f32::from(bg[i]);
        (v + (f32::from(fg[i]) - v) * amount).round() as u8
    })
}

pub(super) fn readability(s: &mut ResolvedSkin) {
    let c = &s.colors;
    let style = s.extension.style;
    let mut need = |fg: &str, bg: &str, min: f32| {
        let r = contrast(c[fg], c[bg]);
        if r < min {
            s.issues.push(format!("{fg} on {bg}: {r:.2} < {min}"));
        }
    };
    for bg in [
        "panel",
        "surface",
        "field",
        "field_hover",
        "row",
        "hover",
        "pressed",
        "selected",
        "accent_dim",
    ] {
        for fg in ["text", "text_strong", "text_bright"] {
            need(fg, bg, 4.5);
        }
    }
    for bg in ["panel", "surface", "field", "row", "hover", "selected"] {
        need("text_dim", bg, 4.5);
    }
    for bg in ["panel", "surface", "row", "hover"] {
        need("accent", bg, 4.5);
    }
    for (fg, bg) in [
        ("text_strong", "control"),
        ("on_accent", "accent_fill"),
        ("on_accent", "accent_fill_hover"),
        ("title_text", "title_bar"),
        ("name_text", "name_field"),
    ] {
        need(fg, bg, 4.5);
    }
    for (fg, bg) in [
        ("playhead", "surface"),
        ("playhead", "row"),
        ("keyframe", "surface"),
        ("accent", "surface"),
        ("success", "surface"),
        ("warning", "panel"),
        ("error", "panel"),
    ] {
        need(fg, bg, 3.);
    }
    need("text_disabled", "panel", 2.);
    if contrast(c["text_disabled"], c["panel"]) >= contrast(c["text_dim"], c["panel"]) {
        s.issues
            .push("text_disabled must be dimmer than text_dim".into());
    }
    if let Some(bg) = style.parts.header_fill {
        for fg in ["text", "text_strong"] {
            if contrast(c[fg], bg) < 4.5 {
                s.issues.push(format!("{fg} on header_fill below 4.5"));
            }
        }
    }
    if let Some(ink) = style.parts.tab_ink
        && contrast(ink, style.parts.header_fill.unwrap_or(c["panel"])) < 3.
    {
        s.issues.push("tab_ink on header below 3".into());
    }
    for (i, (a, &rgb)) in s.labels.iter().enumerate() {
        for (b, &other) in s.labels.iter().skip(i + 1) {
            if difference(rgb, other) < 0.05 {
                s.issues.push(format!("labels {a} and {b} too similar"));
            }
        }
        let bar = mix(c["surface"], rgb, style.timeline.bar_mix);
        if contrast(bar, c["surface"]) < 1.35 {
            s.issues.push(format!("{a} bar on surface below 1.35"));
        }
    }
    if style.background.opacity < 1. {
        // Bound both ends of a photo's possible luminance. No image decoder
        // or GPU is needed to validate a package before installing it.
        for fg in ["text", "text_dim", "text_strong", "text_bright", "accent"] {
            let under = if s.extension.background_file.is_none() {
                c["window"]
            } else if luminance(c[fg]) > luminance(c["panel"]) {
                [255; 3]
            } else {
                [0; 3]
            };
            let bg = mix(under, c["panel"], style.background.opacity);
            if contrast(c[fg], bg) < 4.5 {
                s.issues
                    .push(format!("{fg} on translucent panel below 4.5"));
            }
        }
    }
}
