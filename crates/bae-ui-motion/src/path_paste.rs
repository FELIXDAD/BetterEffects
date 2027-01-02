//! Path and Position conversions as measured in AE 26.2.1. The clipboard
//! carries pixel offsets and relative tangents, independent of world transforms.

use std::{collections::BTreeMap, sync::Arc};

use bae_anim::{Curve, CurveKind, Evaluator};
use bae_model::{BezierPath, ColdSort as _, Keyframe, PrimPath, PrimType, Stage, Time, Value};
use bae_motion::{CopiedKey, KeyRef, query};
use bae_ui::PanelContext;
use serde_json::json;

use crate::session::{CopiedProp, Session};

const POSITION: &str = "transform:position";

#[derive(Clone, Debug)]
pub(crate) enum Source {
    Path {
        route: Arc<BezierPath>,
        offset: [f64; 2],
    },
    Position {
        backwards: bool,
    },
}

fn path_prim(stage: &Stage, path: &PrimPath) -> bool {
    stage
        .prim(path)
        .is_some_and(|p| p.is_a(&PrimType::MASK) || p.is_a(&PrimType::PATH))
}

// Offsets are relative to the centre of the destination comp. A mask uses
// the source dimensions even after moving its layer or changing its anchor.
// Only group translations contribute to a shape path's offset.
fn offset(stage: &Stage, path: &PrimPath, now: Time) -> Option<[f64; 2]> {
    let layer = query::owning_layer(stage, path)?;
    if stage.prim(path)?.is_a(&PrimType::MASK) {
        let size = stage
            .prim(&layer)?
            .value("source")
            .and_then(|v| bae_motion::layer::source_size_and_duration(stage, v.as_prim_ref()?))
            .map_or([0.; 2], |(size, _)| size);
        return Some(size.map(|v| -0.5 * v));
    }
    let mut delta = [0.; 2];
    let mut eval = Evaluator::new();
    for group in path.ancestors().take_while(|p| *p != layer) {
        if stage
            .prim(&group)
            .is_some_and(|p| p.is_a(&PrimType::SHAPE_GROUP))
            && let Some(Value::Vec2([x, y]) | Value::Vec3([x, y, _])) =
                crate::common::current_value(&mut eval, stage, &group, POSITION, now)
        {
            delta[0] += x;
            delta[1] += y;
        }
    }
    Some(delta)
}

pub(crate) fn capture(
    stage: &Stage,
    props: &[CopiedProp],
    path: &PrimPath,
    now: Time,
) -> Option<Source> {
    let [prop] = props else { return None };
    match prop.attr.as_str() {
        "path" if path_prim(stage, path) => {
            let value = match prop.keys.as_slice() {
                [key] => key.keyframe.value.clone(),
                _ => crate::common::current_value(
                    &mut bae_anim::Evaluator::new(),
                    stage,
                    path,
                    "path",
                    now,
                )?,
            };
            let Value::Bezier(mut route) = value else {
                return None;
            };
            if stage.prim(path)?.value("direction").and_then(Value::as_str) == Some("reversed") {
                route = bae_vector::path::reversed(&route).into();
            }
            Some(Source::Path {
                route,
                offset: offset(stage, path, now)?,
            })
        }
        POSITION if prop.rel.is_empty() && prop.keys.len() >= 2 => Some(Source::Position {
            backwards: query::key_timing(stage, path).stretch < 0.,
        }),
        _ => None,
    }
}

/// Only intercept an explicit cross-property paste. An invalid target must
/// not fall back to writing Position on the mask's owning layer.
pub(crate) fn paste(
    cx: &mut PanelContext<'_>,
    s: &mut Session,
    now: Time,
    info: &query::CompInfo,
) -> bool {
    let Some(clip) = &s.clipboard else {
        return false;
    };
    let ([(target, attr)], [prop]) = (s.selected_props.as_slice(), clip.props.as_slice()) else {
        return false;
    };
    let stage = cx.stage;
    let forward = match (prop.attr.as_str(), attr.as_str()) {
        ("path", POSITION) if query::is_layer(stage, target) => true,
        (POSITION, "path") if prop.rel.is_empty() && path_prim(stage, target) => false,
        _ => return false,
    };
    let mut converted = || {
        let source = clip.spatial.as_ref()?;
        if query::locked_layer_of(stage, target).is_some()
            || (forward && bae_motion::dimensions::is_separated(stage, target))
            || (!forward && crate::masks::locked(stage, target))
        {
            return None;
        }
        match source {
            Source::Path {
                route,
                offset: [x, y],
            } if forward => {
                let origin = [
                    x + f64::from(info.width) * 0.5,
                    y + f64::from(info.height) * 0.5,
                ];
                position(cx, target, now, route, origin)
            }
            Source::Position { backwards } if !forward => {
                outline(cx, target, now, &prop.keys, *backwards)
            }
            _ => None,
        }
    };
    if let Some(keys) = converted() {
        s.select_new_keys(keys);
    } else {
        crate::why::say(cx, crate::actions::ids::PASTE, crate::why::DOES_NOT_FIT);
    }
    true
}

fn position(
    cx: &mut PanelContext<'_>,
    target: &PrimPath,
    now: Time,
    path: &BezierPath,
    origin: [f64; 2],
) -> Option<Vec<KeyRef>> {
    let n = path.vertices.len();
    if n < 2 || !path.is_consistent() {
        return None;
    }
    let timing = query::key_timing(cx.stage, target);
    let from = timing.layer_time(now);
    let to = timing.layer_time(now.saturating_add(Time(2 * Time::FLICKS_PER_SECOND)));
    let start = from.min(to);
    let span = from.max(to) - start;
    let last = n - 1 + usize::from(path.closed);
    let backwards = to < from;
    let vector = |[x, y]: [f64; 2]| [x, y, 0.];
    let mut keys: BTreeMap<Time, Keyframe> = BTreeMap::new();
    for i in 0..=last {
        let v = (if backwards { last - i } else { i }) % n;
        let [x, y] = path.vertices[v];
        let mut k = Keyframe::linear(Value::Vec3([origin[0] + x, origin[1] + y, 0.]));
        k.spatial_in = Some(vector(path.in_tangents[v]));
        k.spatial_out = Some(vector(path.out_tangents[v]));
        if backwards {
            std::mem::swap(&mut k.spatial_in, &mut k.spatial_out);
        }
        // A zero-length segment would put two keys at the same time and
        // could replace the fixed endpoint with a roving key.
        if let Some(mut prev) = keys.last_entry()
            && prev.get().value == k.value
            && prev.get().spatial_out == Some([0.; 3])
            && k.spatial_in == Some([0.; 3])
        {
            k.spatial_in = prev.get().spatial_in;
            if i < last || prev.key() == &Time::ZERO {
                prev.get_mut().spatial_out = k.spatial_out;
                continue;
            }
            prev.remove();
        }
        k.flags.roving = i > 0 && i < last;
        keys.insert(Time((span.0 as i128 * i as i128 / last as i128) as i64), k);
    }
    if keys.len() < 2 {
        return None;
    }
    // Rove the path on its own first. A pre-existing fixed key can lie
    // between a vertex's uniform seed and its arrival on the actual curve.
    let times = Curve::new(&keys, CurveKind::Spatial)?.roving_times();
    let copied: Vec<_> = keys
        .into_values()
        .zip(times)
        .map(|(keyframe, offset)| CopiedKey { offset, keyframe })
        .collect();
    let mut landing: Vec<_> = copied
        .iter()
        .map(|c| KeyRef::new(target.clone(), POSITION, start + c.offset))
        .collect();
    // key.paste merges the two tracks, so old keys bound the new roving
    // spans. Predict the resulting selection inside the two fixed endpoints.
    if copied.len() > 2
        && let Some(track) = query::attr_spec(cx.stage, target, POSITION)
    {
        let existing = track
            .keyframes
            .range(start..start + span)
            .map(|(&time, k)| (time, k.clone()))
            .collect();
        let mut combined = Keyframe::by_time(existing);
        if !combined.is_empty() {
            combined.extend(
                copied
                    .iter()
                    .map(|c| (start + c.offset, c.keyframe.clone())),
            );
            let updated = bae_anim::edit::update_auto_values(&combined, CurveKind::Spatial);
            let mut selected = landing.iter_mut();
            let mut next = selected.next();
            for (&before, &after) in combined.keys().zip(updated.keys()) {
                if let Some(k) = &mut next
                    && k.time == before
                {
                    k.time = after;
                    next = selected.next();
                }
            }
        }
    }
    cx.invoke_with(
        "key.paste",
        json!({"path":target, "attr":POSITION, "time":start, "keys":copied}),
    );
    Some(landing)
}

fn outline(
    cx: &mut PanelContext<'_>,
    target: &PrimPath,
    now: Time,
    keys: &[CopiedKey],
    backwards: bool,
) -> Option<Vec<KeyRef>> {
    let mut keys: Vec<_> = keys.iter().collect();
    keys.cold_sort_by_key(|k| k.offset);
    if backwards {
        keys.reverse();
    }
    let mut route = BezierPath::default();
    let vector = |t: Option<[f64; 3]>| {
        let [x, y, _] = t.unwrap_or_default();
        [x, y]
    };
    for key in keys {
        let k = &key.keyframe;
        let Value::Vec3([x, y, _]) = k.value else {
            return None;
        };
        route.vertices.push([x, y]);
        let (a, b) = (vector(k.spatial_in), vector(k.spatial_out));
        route.in_tangents.push(if backwards { b } else { a });
        route.out_tangents.push(if backwards { a } else { b });
    }
    // Even coincident endpoints remain two distinct vertices of an open
    // path. Replacing the complete shape also removes old feather points.
    let time = query::to_key_time(cx.stage, target, now);
    let mut params = json!(route);
    params["path"] = json!(target);
    params["time"] = json!(time);
    cx.invoke_with("path.set_vertices", params);
    Some(
        if query::attr_spec(cx.stage, target, "path").is_some_and(|a| a.is_animated()) {
            vec![KeyRef::new(target.clone(), "path", time)]
        } else {
            vec![]
        },
    )
}
