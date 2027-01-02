//! Editing imported nodes keeps the layer as the unit shared with the AE UI.
use super::keys::Target;
use crate::{common, session::SharedSession};
use bae_anim::{
    EvaluatedLayer, LayerSource,
    glam::{DMat4, DVec3, EulerRot},
    model_objects::ObjectState,
};
use bae_model::{PrimPath, Time, Value, asset::ObjectKey};
use bae_motion::{model_objects::Edit, query};
use bae_render::model::{self, Model};
use bae_ui::PanelContext;
use egui::{Context, Id};
use std::sync::Arc;

pub(super) fn model(cx: &PanelContext<'_>, layer: &PrimPath) -> Option<Arc<Model>> {
    let source = cx.stage.prim(layer)?.value("source")?.as_prim_ref()?;
    let asset = cx.stage.prim(source)?;
    if asset.value("kind")?.as_str()? != "model" {
        return None;
    }
    let path = crate::import::asset_files(common::project_place(cx.resources).as_deref())
        .file(&asset)
        .ok()??;
    match model::get_file(&model::ModelFile::of(&asset, path), false) {
        model::State::Ready(m) if !m.objects.nodes.is_empty() => Some(m),
        _ => None,
    }
}

#[derive(Clone, Default)]
pub(super) struct Selection {
    pub layer: Option<PrimPath>,
    pub keys: Vec<ObjectKey>,
}

impl Selection {
    pub fn get(ctx: &Context) -> Self {
        ctx.data(|d| d.get_temp(Id::new("blend.objects")))
            .unwrap_or_default()
    }

    pub fn save(self, ctx: &Context) {
        ctx.data_mut(|d| d.insert_temp(Id::new("blend.objects"), self));
        ctx.request_repaint();
    }

    pub fn for_layer(&self, layer: &PrimPath) -> &[ObjectKey] {
        if self.layer.as_ref() == Some(layer) {
            &self.keys
        } else {
            &[]
        }
    }

    pub fn toggle(&mut self, layer: &PrimPath, key: ObjectKey, shift: bool) {
        if !shift || self.layer.as_ref() != Some(layer) {
            self.keys.clear();
            self.layer = Some(layer.clone());
        }
        if let Some(i) = self.keys.iter().position(|k| k.path == key.path) {
            self.keys.remove(i);
        } else {
            self.keys.insert(0, key);
        }
    }
}

pub(super) fn state(
    model: &Model,
    layer: &EvaluatedLayer,
    stage: &bae_model::Stage,
) -> Vec<model::objects::Instance> {
    let pose = model.motion.as_ref().and_then(|motion| {
        let LayerSource::Asset { time, .. } = &layer.source else {
            return None;
        };
        let p = stage.prim(&layer.path)?;
        let clip = p.value("model:clip")?.as_str()?.to_owned();
        if clip.is_empty() {
            return None;
        }
        let repeats = p.value("model:after_end").and_then(Value::as_str) == Some("loop");
        bae_render::Playing {
            clip,
            seconds: time.as_seconds(),
            repeats,
        }
        .pose(motion)
    });
    model
        .objects
        .instances(&layer.objects, pose.as_ref().map(|p| p.world.as_slice()))
}

#[derive(Clone)]
pub(super) struct Part {
    current: ObjectState,
    base: DMat4,
}
#[derive(Clone)]
pub(super) struct Batch(pub Vec<Part>);

pub(super) fn target(
    cx: &PanelContext<'_>,
    l: &EvaluatedLayer,
    selection: &Selection,
    target: &mut Target,
) -> Option<(DVec3, f64)> {
    let keys = selection.for_layer(&l.path);
    if keys.is_empty() {
        return None;
    }
    let model = model(cx, &l.path)?;
    let tree = &model.objects;
    let instances = state(&model, l, cx.stage);
    let matrix = l.world_matrix * model.layer_matrix();
    let mut origin = DVec3::ZERO;
    let mut parts = Vec::new();
    let mut selected = vec![false; tree.nodes.len()];
    for key in keys {
        if let Some(i) = tree.resolve(key) {
            selected[i] = true
        }
    }
    let mut lo = DVec3::splat(f64::INFINITY);
    let mut hi = -lo;
    let mut included = selected.clone();
    for (i, node) in tree.nodes.iter().enumerate() {
        // The frame command uses geometry bounds, while transforms use each
        // imported origin. Empty parents include visible descendants.
        if node.parent.is_some_and(|p| included[p]) {
            included[i] = true;
        }
        if included[i] && !instances[i].hidden && !node.parts.is_empty() {
            let [a, b] = node.bounds.map(|v| DVec3::from_array(v.map(f64::from)));
            let world = matrix * instances[i].world;
            let centre = world.transform_point3((a + b) * 0.5);
            let half = (b - a) * 0.5;
            let extents = world.x_axis.truncate().abs() * half.x
                + world.y_axis.truncate().abs() * half.y
                + world.z_axis.truncate().abs() * half.z;
            lo = lo.min(centre - extents);
            hi = hi.max(centre + extents);
        }
        if !selected[i] {
            continue;
        }
        let mut parent = node.parent;
        while let Some(p) = parent {
            if selected[p] {
                break;
            }
            parent = tree.nodes[p].parent;
        }
        if parent.is_some() {
            continue;
        }
        let instance = instances[i];
        let base = matrix * instance.base;
        if instance.hidden || !base.inverse().is_finite() {
            continue;
        }
        let mut current = instance
            .edit
            .map(|k| l.objects[k].clone())
            .unwrap_or_else(|| ObjectState::new(node.key.clone()));
        current.source = node.key.clone();
        let world = matrix * instance.world;
        origin += world.w_axis.truncate();
        target.world = world * DMat4::from_scale(DVec3::new(1., -1., -1.));
        parts.push(Part { base, current });
    }
    if !parts.is_empty() {
        target.origin = origin / parts.len() as f64;
        target.parent = DMat4::IDENTITY;
        target.objects = Some(Batch(parts));
        if lo.is_finite() && hi.is_finite() {
            return Some(((lo + hi) * 0.5, (hi - lo).max_element() * 0.5));
        }
        return Some((target.origin, 0.));
    }
    None
}

pub(super) fn commit(
    cx: &mut PanelContext<'_>,
    layer: &PrimPath,
    time: Time,
    edits: Vec<Edit>,
    auto: bool,
) {
    if edits.is_empty() {
        return;
    }
    let time = query::to_key_time(cx.stage, layer, time);
    cx.invoke_with(
        "model.edit_objects",
        serde_json::json!({"layer":layer,"time":time,"auto_key":auto,"edits":edits}),
    );
}

impl Batch {
    pub fn keyframe(&self, cx: &mut PanelContext<'_>, layer: &PrimPath, time: Time) {
        let edits = self
            .0
            .iter()
            .map(|part| {
                let item = &part.current;
                Edit {
                    slot: None,
                    source: item.source.clone(),
                    node: item.node.clone(),
                    values: vec![
                        ("transform:position".into(), Value::Vec3(item.position)),
                        (
                            "transform:orientation".into(),
                            Value::Vec3(item.orientation),
                        ),
                        ("transform:scale".into(), Value::Vec3(item.scale)),
                    ],
                }
            })
            .collect();
        commit(cx, layer, time, edits, true);
    }

    pub fn change(&self, attr: &str, v: [f64; 3], pivot: DVec3) -> Vec<ObjectState> {
        let transform = match attr {
            "transform:position" => DMat4::from_translation(DVec3::from_array(v)),
            "transform:scale" => DMat4::from_scale(DVec3::from_array(v) / 100.),
            _ => bae_render::camera::xyz_rotation(DVec3::from_array(v)),
        };
        let delta = DMat4::from_translation(pivot) * transform * DMat4::from_translation(-pivot);
        self.0
            .iter()
            .map(|part| {
                let mut item = part.current.clone();
                let local = part.base.inverse() * delta * part.base * item.delta();
                item.position = local.w_axis.truncate().to_array();
                if attr != "transform:position" {
                    let (scale, rot, _) = local.to_scale_rotation_translation();
                    let (x, y, z) = rot.to_euler(EulerRot::XYZ);
                    if attr == "transform:scale" && scale.is_finite() {
                        item.scale = (scale * 100.).to_array();
                    }
                    if attr == "transform:orientation" && rot.is_finite() {
                        item.orientation = [x, y, z].map(f64::to_degrees);
                    }
                }
                item
            })
            .collect()
    }
    pub fn apply(
        &self,
        cx: &mut PanelContext<'_>,
        session: &SharedSession,
        drag: &super::keys::Drag,
        values: Vec<ObjectState>,
        finish: bool,
    ) {
        let live = if finish {
            common::Edit::Cancel
        } else {
            let Ok(serialized) = serde_json::to_string(&values) else {
                return;
            };
            common::Edit::Live(Value::String(serialized))
        };
        common::apply_edit(cx, session, &drag.layer, "model:preview", drag.time, live);
        if finish {
            let edits = values
                .into_iter()
                .zip(&self.0)
                .map(|(item, part)| {
                    let mut values = Vec::new();
                    for (attr, before, after) in [
                        ("transform:position", part.current.position, item.position),
                        (
                            "transform:orientation",
                            part.current.orientation,
                            item.orientation,
                        ),
                        ("transform:scale", part.current.scale, item.scale),
                    ] {
                        if attr == drag.attr
                            || before.iter().zip(after).any(|(a, b)| (a - b).abs() > 1e-8)
                        {
                            values.push((attr.into(), Value::Vec3(after)));
                        }
                    }
                    Edit {
                        slot: None,
                        source: item.source,
                        node: item.node,
                        values,
                    }
                })
                .collect();
            let auto = session.lock().auto_key;
            commit(cx, &drag.layer, drag.time, edits, auto);
        }
    }
}

#[derive(Clone)]
pub(super) enum Kind {
    Layer,
    Collection,
    Object(ObjectState),
    Orphan(PrimPath),
}

pub(super) struct Row {
    pub layer: PrimPath,
    pub name: String,
    pub depth: usize,
    pub kind: Kind,
    pub branch: Option<(Id, bool)>,
}
impl Row {
    pub fn branch(&mut self, ctx: &Context, key: &str, search: &str) -> bool {
        let id = Id::new(("blend.collapse", &self.layer, key));
        let open = !search.is_empty() || !ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or_default();
        self.branch = Some((id, open));
        open
    }
    pub fn choose(&self, ctx: &Context, cx: &mut PanelContext<'_>, shift: bool, eye: bool) {
        let session = common::session(cx.resources);
        let mut parts = Selection::get(ctx);
        match &self.kind {
            Kind::Orphan(node) => {
                if let [key] = parts.for_layer(&self.layer) {
                    let edit = Edit {
                        slot: None,
                        source: key.clone(),
                        node: Some(node.clone()),
                        values: Vec::new(),
                    };
                    commit(cx, &self.layer, Time::ZERO, vec![edit], false);
                } else {
                    super::widgets::notice(cx, "Select an object");
                }
            }
            Kind::Collection => {}
            Kind::Object(item) if eye => {
                let edit = Edit {
                    slot: None,
                    source: item.source.clone(),
                    node: item.node.clone(),
                    values: vec![("object:hidden".into(), Value::Bool(!item.hidden))],
                };
                let time = session.lock().active_time();
                commit(cx, &self.layer, time, vec![edit], false);
            }
            Kind::Object(item) => {
                parts.toggle(&self.layer, item.source.clone(), shift);
                let mut s = session.lock();
                if !shift {
                    s.selected_layers.clear();
                }
                s.selected_layers.retain(|p| p != &self.layer);
                if !parts.keys.is_empty() {
                    s.selected_layers.insert(0, self.layer.clone())
                }
                s.selected_props.clear();
                s.selected_effects.clear();
                s.selected_keys.clear();
                drop(s);
                parts.save(ctx);
            }
            Kind::Layer => {}
        }
    }
}

pub(super) fn rows(
    ctx: &Context,
    cx: &PanelContext<'_>,
    comp: &PrimPath,
    search: &str,
) -> Vec<Row> {
    let mut rows = Vec::new();
    let time = common::session(cx.resources).lock().active_time();
    let mut scene = None;
    for layer in query::comp_layers(cx.stage, comp) {
        let name = super::scene::object_label(&query::display_name_of(cx.stage, &layer)).to_owned();
        let show = search.is_empty() || name.to_lowercase().contains(search);
        let mut row = Row {
            layer: layer.clone(),
            name,
            depth: 0,
            kind: Kind::Layer,
            branch: None,
        };
        let Some(model) = model(cx, &layer) else {
            if show {
                rows.push(row);
            }
            continue;
        };
        let open = row.branch(ctx, "layer", search);
        let start = rows.len();
        rows.push(row);
        if !open {
            continue;
        }
        let tree = &model.objects;
        let scene = scene.get_or_insert_with(|| {
            common::action_eval(cx.resources)
                .evaluate_comp(cx.stage, comp, time)
                .ok()
        });
        let edits = scene
            .as_ref()
            .and_then(|s| s.layer(&layer))
            .map_or(&[][..], |l| l.objects.as_ref());
        let bindings = tree.bindings(edits);
        let mut keep = vec![show; tree.nodes.len()];
        let mut children = vec![Vec::<usize>::new(); keep.len()];
        let mut roots = std::collections::BTreeMap::<Vec<String>, Vec<usize>>::new();
        for (i, node) in tree.nodes.iter().enumerate().rev() {
            if !show
                && (node.key.name.to_lowercase().contains(search)
                    || node
                        .collections
                        .iter()
                        .flatten()
                        .any(|name| name.to_lowercase().contains(search)))
            {
                keep[i] = true
            }
            if !keep[i] {
                continue;
            }
            if let Some(p) = node.parent {
                children[p].push(i);
                keep[p] = true;
            } else if node.collections.is_empty() {
                roots.entry(Vec::new()).or_default().push(i);
            } else {
                for path in &node.collections {
                    roots.entry(path.clone()).or_default().push(i)
                }
            }
        }
        let mut last = Vec::<String>::new();
        let mut blocked = usize::MAX;
        for (path, indices) in roots {
            let shared = last.iter().zip(&path).take_while(|(a, b)| a == b).count();
            if shared < blocked {
                blocked = usize::MAX;
                for (d, name) in path.iter().enumerate().skip(shared) {
                    let mut group = Row {
                        layer: layer.clone(),
                        name: name.clone(),
                        depth: d + 1,
                        kind: Kind::Collection,
                        branch: None,
                    };
                    let open = group.branch(ctx, &format!("collection/{:?}", &path[..=d]), search);
                    rows.push(group);
                    if !open {
                        blocked = d + 1;
                        break;
                    }
                }
            }
            last = path;
            if blocked != usize::MAX {
                continue;
            }
            let mut stack: Vec<_> = indices.into_iter().map(|i| (i, last.len() + 1)).collect();
            while let Some((i, depth)) = stack.pop() {
                let node = &tree.nodes[i];
                let mut item = bindings[i]
                    .map(|n| edits[n].clone())
                    .unwrap_or_else(|| ObjectState::new(node.key.clone()));
                item.source = node.key.clone();
                let mut row = Row {
                    layer: layer.clone(),
                    depth,
                    name: node.key.name.clone(),
                    kind: Kind::Object(item),
                    branch: None,
                };
                if !children[i].is_empty() && row.branch(ctx, &node.key.path, search) {
                    stack.extend(children[i].iter().map(|c| (*c, depth + 1)));
                }
                rows.push(row);
            }
        }
        for (i, item) in edits.iter().enumerate() {
            if !bindings.contains(&Some(i))
                && let Some(node) = &item.node
                && (show || item.source.name.to_lowercase().contains(search))
            {
                rows.push(Row {
                    layer: layer.clone(),
                    name: format!("{} · {}", super::text("Unlinked"), item.source.name),
                    depth: 1,
                    kind: Kind::Orphan(node.clone()),
                    branch: None,
                });
            }
        }
        if !show && rows.len() == start + 1 {
            rows.pop();
        }
    }
    rows
}

/// A local view is a viewport mask. The source, timeline, selection and
/// project's undo history remain available when leaving local view.
#[derive(Clone)]
struct LocalView {
    comp: PrimPath,
    selection: Selection,
}
pub(super) fn toggle_local(ctx: &Context, comp: &PrimPath) {
    let selection = Selection::get(ctx);
    ctx.data_mut(|d| {
        let id = Id::new("blend.local");
        if d.get_temp::<LocalView>(id).is_some() {
            d.remove::<LocalView>(id);
        } else if !selection.keys.is_empty() {
            d.insert_temp(
                id,
                LocalView {
                    comp: comp.clone(),
                    selection,
                },
            );
        }
    });
    ctx.request_repaint();
}

pub(crate) fn isolate(
    ctx: &Context,
    cx: &PanelContext<'_>,
    comp: &mut Arc<bae_anim::EvaluatedComp>,
) -> bool {
    let Some(local) = ctx.data(|d| d.get_temp::<LocalView>(Id::new("blend.local"))) else {
        return false;
    };
    if local.comp != comp.path {
        return false;
    }
    let Some(path) = &local.selection.layer else {
        return false;
    };
    let Some(model) = model(cx, path) else {
        return false;
    };
    let tree = &model.objects;
    let mut selected = vec![false; tree.nodes.len()];
    for key in &local.selection.keys {
        if let Some(i) = tree.resolve(key) {
            selected[i] = true
        }
    }
    if !selected.contains(&true) {
        return false;
    }
    let mut keep = selected.clone();
    for (i, node) in tree.nodes.iter().enumerate() {
        if let Some(p) = node.parent
            && keep[p]
        {
            keep[i] = true;
        }
    }
    for (i, node) in tree.nodes.iter().enumerate().rev() {
        if let Some(p) = node.parent
            && keep[i]
        {
            keep[p] = true;
        }
    }
    for layer in &mut Arc::make_mut(comp).layers {
        if &layer.path != path {
            if layer.camera.is_none() && layer.light.is_none() {
                layer.visible = false;
                layer.switches.enabled = false;
            }
            continue;
        }
        let mut edits = layer.objects.to_vec();
        let bindings = tree.bindings(&edits);
        for (i, node) in tree.nodes.iter().enumerate() {
            if keep[i] || node.parent.is_some_and(|p| !keep[p]) {
                continue;
            }
            if let Some(n) = bindings[i] {
                edits[n].hidden = true;
            } else {
                let mut edit = ObjectState::new(node.key.clone());
                edit.hidden = true;
                edits.push(edit);
            }
        }
        layer.objects = edits.into();
    }
    true
}

pub(super) fn visibility(
    ctx: &Context,
    cx: &mut PanelContext<'_>,
    comp: &PrimPath,
    time: Time,
    show: bool,
) {
    let parts = Selection::get(ctx);
    let Ok(scene) = common::action_eval(cx.resources).evaluate_comp(cx.stage, comp, time) else {
        return;
    };
    for layer in &scene.layers {
        let keys = parts.for_layer(&layer.path);
        if (!show && keys.is_empty()) || query::is_locked(cx.stage, &layer.path) {
            continue;
        }
        let Some(model) = model(cx, &layer.path) else {
            continue;
        };
        let bindings = model.objects.bindings(&layer.objects);
        let mut edits = Vec::new();
        for (i, node) in model.objects.nodes.iter().enumerate() {
            let existing = bindings[i].map(|n| &layer.objects[n]);
            if if show {
                existing.is_some_and(|o| o.hidden)
            } else {
                keys.contains(&node.key)
            } {
                edits.push(Edit {
                    slot: None,
                    source: node.key.clone(),
                    node: existing.and_then(|o| o.node.clone()),
                    values: vec![("object:hidden".into(), Value::Bool(!show))],
                });
            }
        }
        commit(cx, &layer.path, time, edits, false);
    }
    if !show && let Some(layer) = parts.layer {
        common::session(cx.resources)
            .lock()
            .selected_layers
            .retain(|p| *p != layer);
        Selection::default().save(ctx);
    }
}
