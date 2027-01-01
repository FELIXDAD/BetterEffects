//! Timeline clipboard conversions. A path is in layer (or shape group) space,
//! whereas Position is in parent space. Keep the source space at Copy, even if
//! the layer changes or is cut before Paste.

use std::{collections::BTreeMap, sync::Arc};

use bae_anim::glam::{DMat4, DVec3, DVec4};
use bae_model::{BezierPath, ColdSort as _, Keyframe, PrimPath, PrimType, Stage, Time, Value};
use bae_motion::{CopiedKey, KeyRef, query};
use bae_ui::PanelContext;
use serde_json::json;

use crate::session::{CopiedProp, Session};

const POSITION: &str = "transform:position";

#[derive(Clone, Debug)]
pub(crate) struct Source {
    to_comp: DMat4,
    path: Option<Arc<BezierPath>>,
    backwards: bool,
}

fn path_prim(stage: &Stage, path: &PrimPath) -> bool {
    stage
        .prim(path)
        .is_some_and(|p| p.is_a(&PrimType::MASK) || p.is_a(&PrimType::PATH))
}

// Match the vector scene's transform order, including skew and its axis.
fn group_space(group: &bae_anim::EvaluatedPrim) -> DMat4 {
    let pair = |name, default| match group.get(name) {
        Some(Value::Vec2(v)) => *v,
        Some(Value::Vec3([x, y, _])) => [*x, *y],
        _ => default,
    };
    let [a, b, c, d, x, y] = bae_vector::GroupTransform {
        anchor_point: pair("transform:anchor_point", [0.; 2]),
        position: pair("transform:position", [0.; 2]),
        scale: pair("transform:scale", [100.; 2]),
        skew: group.f64("transform:skew").unwrap_or_default(),
        skew_axis: group.f64("transform:skew_axis").unwrap_or_default(),
        rotation: group.f64("transform:rotation").unwrap_or_default(),
        ..Default::default()
    }
    .matrix()
    .as_coeffs();
    DMat4::from_cols(
        DVec4::new(a, b, 0., 0.),
        DVec4::new(c, d, 0., 0.),
        DVec4::Z,
        DVec4::new(x, y, 0., 1.),
    )
}

fn space(stage: &Stage, path: &PrimPath, now: Time) -> Option<DMat4> {
    let layer = query::owning_layer(stage, path)?;
    if layer == *path && stage.prim(path)?.value("parent").is_none() {
        return Some(DMat4::IDENTITY);
    }
    let comp = query::owning_comp(stage, &layer)?;
    let evaluated =
        bae_anim::evaluate_layers_alone(stage, &comp, std::slice::from_ref(&layer), now)
            .or_else(|| bae_anim::evaluate_comp(stage, &comp, now).ok())?;
    let owner = evaluated.layer(&layer)?;
    if layer == *path {
        return Some(evaluated.parent_space(owner));
    }
    let mut m = owner.world_matrix;
    if stage.prim(path)?.is_a(&PrimType::PATH) {
        let mut items = owner.contents.as_ref();
        while let Some(group) = items.iter().find(|p| p.path.is_ancestor_of(path)) {
            if group.prim_type.as_ref() == Some(&PrimType::SHAPE_GROUP) {
                m *= group_space(group);
            }
            items = &group.children;
        }
    }
    Some(m)
}

pub(crate) fn capture(
    stage: &Stage,
    props: &[CopiedProp],
    path: &PrimPath,
    now: Time,
) -> Option<Box<Source>> {
    let [prop] = props else { return None };
    let (shape, backwards) = match prop.attr.as_str() {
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
            (Some(route), false)
        }
        POSITION if prop.rel.is_empty() && prop.keys.len() >= 2 => {
            (None, query::key_timing(stage, path).stretch < 0.)
        }
        _ => return None,
    };
    Some(Box::new(Source {
        to_comp: space(stage, path, now)?,
        path: shape,
        backwards,
    }))
}

/// Only intercept an explicit cross-property paste. An invalid target must
/// not fall back to writing Position on the mask's owning layer.
pub(crate) fn paste(cx: &mut PanelContext<'_>, s: &mut Session, now: Time) -> bool {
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
        let source = clip.spatial.as_deref()?;
        if query::locked_layer_of(stage, target).is_some()
            || (forward && bae_motion::dimensions::is_separated(stage, target))
            || (!forward && crate::masks::locked(stage, target))
        {
            return None;
        }
        let dest = space(stage, target, now)?;
        if dest.determinant() == 0. {
            return None;
        }
        let map = dest.inverse() * source.to_comp;
        if !map.is_finite() {
            return None;
        }
        if forward {
            position(cx, target, now, source.path.as_deref()?, map)
        } else {
            outline(cx, target, now, &prop.keys, source.backwards, map)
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
    map: DMat4,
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
    let vector = |[x, y]: [f64; 2]| map.transform_vector3(DVec3::new(x, y, 0.)).to_array();
    let mut keys: BTreeMap<Time, Keyframe> = BTreeMap::new();
    for i in 0..=last {
        let v = (if backwards { last - i } else { i }) % n;
        let [x, y] = path.vertices[v];
        let point = map.transform_point3(DVec3::new(x, y, 0.));
        let mut k = Keyframe::linear(Value::Vec3(point.to_array()));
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
    // The command re-times the roving keys by arc length. Predict those
    // exact times for selection instead of selecting the seed times.
    let times = bae_anim::Curve::new(&keys, bae_anim::CurveKind::Spatial)?.roving_times();
    let landing = times
        .into_iter()
        .map(|t| KeyRef::new(target.clone(), POSITION, start + t))
        .collect();
    let copied: Vec<_> = keys
        .into_iter()
        .map(|(offset, keyframe)| CopiedKey { offset, keyframe })
        .collect();
    cx.invoke_with(
        "key.paste",
        json!({"path":target, "attr":POSITION, "time":start, "keys":copied, "replace_span":true}),
    );
    Some(landing)
}

fn outline(
    cx: &mut PanelContext<'_>,
    target: &PrimPath,
    now: Time,
    keys: &[CopiedKey],
    backwards: bool,
    map: DMat4,
) -> Option<Vec<KeyRef>> {
    let mut keys: Vec<_> = keys.iter().collect();
    keys.cold_sort_by_key(|k| k.offset);
    if backwards {
        keys.reverse();
    }
    let mut route = BezierPath::default();
    let vector = |t: Option<[f64; 3]>| {
        map.transform_vector3(DVec3::from_array(t.unwrap_or_default()))
            .truncate()
            .to_array()
    };
    for key in keys {
        let k = &key.keyframe;
        let Value::Vec3(p) = k.value else { return None };
        route.vertices.push(
            map.transform_point3(DVec3::from_array(p))
                .truncate()
                .to_array(),
        );
        let (a, b) = (vector(k.spatial_in), vector(k.spatial_out));
        route.in_tangents.push(if backwards { b } else { a });
        route.out_tangents.push(if backwards { a } else { b });
    }
    if route.vertices.len() > 2 && route.vertices.first() == route.vertices.last() {
        route.closed = true;
        route.vertices.pop();
        route.in_tangents[0] = route.in_tangents.pop()?;
        route.out_tangents.pop();
    }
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
