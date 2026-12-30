//! Roto Brush (`ADBE Samurai`). Its parameters have names, not numbers: here is which of them
//! each one is, in the order of After Effects' own list (AE 26.2.1; the same in every project
//! looked at). Segmentation precedes the effect in the parade, while strokes
//! live inside its property group.

use super::*;
use bae_model::effect::param_attr;
use bae_vision::{FROZEN, SPAN, samurai};

pub(super) const EFFECT: &str = "ADBE Samurai";
pub const STROKES: &str = "ADBE Samurai Strokes Group";
pub(super) const RAW_STROKES: &str = "ae:ADBE_Samurai_Strokes_Group";
pub(super) const INPUT: &str = "ADBE Samurai Paint-0000";

pub(super) fn read(
    fx: &Effects<'_>,
    effect: &mut PrimTree,
    text: &[u8],
    group: Option<&Chunk<'_>>,
    report: &mut Vec<ReportItem>,
) {
    let path = format!("{}/effects/{}", fx.layer_path, effect.name);
    let spec = &mut effect.spec;
    let rate = FrameRate::from_fps(fx.clock.fps);
    let mut spans = Vec::new();
    if !text.is_empty() {
        if let Some(table) = samurai::parse(text, rate) {
            spans = table.spans;
            if let Some(data) = table.frozen {
                set(spec, &param_attr(FROZEN), Value::Bytes(data));
            }
            if table.damaged {
                unsupported(
                    report,
                    &path,
                    Some(EFFECT),
                    "damaged frozen Roto Brush frame",
                );
            }
        } else {
            set(
                spec,
                &param_attr(FROZEN),
                Value::Bytes(samurai::unavailable(text)),
            );
            unsupported(
                report,
                &path,
                Some(EFFECT),
                "unrecognized Roto Brush segmentation table",
            );
        }
    }
    if !spans.is_empty() {
        set(spec, &param_attr(SPAN), bae_vision::span_value(&spans));
    }
    let Some(group) = group else { return };
    let mut strokes = Vec::new();
    let mut partial = false;
    // Paint atoms are stored newest first. A pnta separates the match name
    // from its group, so group_item() cannot find these atoms.
    for [tool, atom] in group.children.array_windows().rev() {
        if !atom.is_list(b"tdgp") || !group_enabled(atom) {
            continue;
        }
        let kind = Fields(tool.data).u32(0);
        if !tool.is(b"pnta") || !matches!(kind, Some(5 | 6)) {
            partial = true;
            continue;
        }
        let Some((mut at, radius, points)) = stroke(atom, fx.size) else {
            partial = true;
            continue;
        };
        // AE writes some stroke times a fraction of a tick off the base.
        if let Some(span) = spans
            .iter()
            .find(|s| (s.base - at).as_seconds().abs() < 0.0001)
        {
            at = span.base;
        }
        bae_vision::append_stroke(
            &mut strokes,
            at,
            if kind == Some(6) { -radius } else { radius },
            &points,
        );
    }
    if partial {
        unsupported(
            report,
            &path,
            Some(STROKES),
            "unsupported Roto Brush stroke geometry or tool",
        );
    }
    if !strokes.is_empty() {
        set(
            spec,
            &param_attr(bae_vision::STROKES),
            Value::FloatList(strokes),
        );
    }
    if group.child(b"pnta").is_some() {
        set(spec, RAW_STROKES, Value::Bytes(group.data.to_vec().into()));
    }
}

fn stroke(atom: &Chunk<'_>, [w, h, _]: [f64; 3]) -> Option<(Time, f64, Vec<[f64; 2]>)> {
    let numbers =
        |group: &Chunk<'_>, name, n| Some(doubles(raw_prop(group.group_item(name)?).cdat?, n));
    let duration = numbers(atom, paint::DURATION, 2)?;
    let [start, length] = duration[..] else {
        return None;
    };
    if !start.is_finite() || !length.is_finite() || length <= 0. {
        return None;
    }
    let shapes = atom.group_item(paint::SHAPE)?.list_child(b"omks")?;
    if shapes
        .children
        .iter()
        .filter(|c| c.is_list(b"shap"))
        .count()
        != 1
    {
        return None;
    }
    let mut path = bezier(shapes.list_child(b"shap")?, (w, h))?;
    if let Some(transform) = atom.group_item("ADBE Paint Transform") {
        if transform.group_item("ADBE Paint Scale").is_some()
            || transform.group_item("ADBE Paint Rotation").is_some()
        {
            return None;
        }
        let offset = |name| numbers(transform, name, 2).unwrap_or_default();
        let position = offset("ADBE Paint Position");
        let anchor = offset("ADBE Paint Anchor Point");
        for p in &mut path.vertices {
            for (i, size) in [w, h].into_iter().enumerate() {
                p[i] += size
                    * (position.get(i).copied().unwrap_or(0.)
                        - anchor.get(i).copied().unwrap_or(0.));
            }
        }
    }
    let diameter = atom
        .group_item("ADBE Paint Properties")
        .and_then(|g| numbers(g, "ADBE Paint Diameter", 1))
        .and_then(|v| v.first().copied())
        .unwrap_or(13.);
    if path.vertices.is_empty()
        || !diameter.is_finite()
        || path.vertices.iter().flatten().any(|v| !v.is_finite())
    {
        return None;
    }
    Some((
        Time::from_seconds(start),
        diameter.clamp(1., 200.) / 2.,
        path.vertices,
    ))
}

pub(super) const PARAMS: [(&str, i32); 43] = [
    ("/propagation_method", 1),
    ("/fm_quality", 2),
    ("/roto brush propagation", 3),
    ("/winsize", 4),
    ("/viewsearchregion", 5),
    ("/use_adobecut_too", 6),
    ("/staticdamping", 7),
    ("/dynamicdamping", 8),
    ("/edgedetection", 9),
    ("/enfromulate", 10),
    ("/10", 11),
    ("/invertforegroundbackground", 12),
    ("/rmrefinematteenable", 13),
    ("/refine_rb_groupstart", 14),
    ("/spatialsmoothing2", 15),
    ("/spatialsoftness2", 16),
    ("/rmshiftedges", 17),
    ("/rmreducechatter", 18),
    ("/18", 19),
    ("/renderHB", 20),
    ("/baserefineedgeradius", 21),
    ("/rmrefinematte2enable", 22),
    ("/refine_hb_groupstart", 23),
    ("/HBspatialsmoothing", 24),
    ("/HBspatialsoftness2", 25),
    ("/HBspatialcontrast", 26),
    ("/HBspatialchoke", 27),
    ("/chatter_reduction2", 28),
    ("/rm2reducechatter", 29),
    ("/29", 30),
    ("/rmusemotionblur", 31),
    ("/mblur_groupstart", 32),
    ("/rmsamplesperframe", 33),
    ("/rmshutterangle", 34),
    ("/rmhigherquality", 35),
    ("/35", 36),
    ("/rmcleanedgecolors", 37),
    ("/decontam_groupstart", 38),
    ("/rmcleaningamount", 39),
    ("/rmextendedcleaning", 40),
    ("/rmadditionalcleaningradius", 41),
    ("/rmviewedgecleaningmap", 42),
    ("/42", 43),
];
