//! Object picking and edit-mode vertex selection for the 3D viewport.
use super::{input::Action, keys::Target, objects, scene, theme};
use crate::{common, render::View};
use bae_anim::{
    EvaluatedComp,
    glam::{DMat4, DVec3},
};
use bae_model::{PrimPath, Value};
use bae_motion::query;
use bae_render::camera::Projection;
use egui::{Context, Id, Pos2, Rect, Response, Stroke, Ui};
use std::sync::Arc;

#[derive(Clone, Default)]
struct Selection {
    start: Option<Pos2>,
    armed: bool,
    ignore_release: bool,
    last_all: Option<f64>,
    vertices: Vec<bool>,
}

#[derive(Clone)]
pub(super) struct Vertices {
    selected: Vec<bool>,
    original: Arc<bae_render::model::Model>,
    offsets: Vec<f64>,
}
impl Vertices {
    pub fn modify(&self, attr: &str, value: [f64; 3], target: &Target) -> Value {
        let pivot = target.origin;
        let change = match attr {
            "transform:position" => DMat4::from_translation(DVec3::from_array(value)),
            "transform:scale" => DMat4::from_scale(DVec3::from_array(value) / 100.),
            _ => bae_render::camera::xyz_rotation(DVec3::from_array(value)),
        };
        let local = target.world.inverse()
            * DMat4::from_translation(pivot)
            * change
            * DMat4::from_translation(-pivot)
            * target.world;
        let mut offsets = self.offsets.clone();
        let points = &self.original.parts[0].positions;
        offsets.resize(points.len() * 3, 0.);
        for (i, p) in points.iter().enumerate() {
            if self.selected[i] {
                let p = DVec3::from_array(p.map(f64::from));
                let delta = local.transform_point3(p) - p;
                for n in 0..3 {
                    offsets[3 * i + n] += delta[n];
                }
            }
        }
        Value::FloatList(offsets)
    }
}

pub(super) fn enqueue(ctx: &Context, action: Action) {
    ctx.data_mut(|d| d.insert_temp(Id::new("blend.select"), action));
}

fn hit(
    cx: &bae_ui::PanelContext<'_>,
    comp: &EvaluatedComp,
    view: &View,
    pos: Pos2,
) -> Option<(PrimPath, Option<bae_model::asset::ObjectKey>)> {
    let (camera, size) = view.camera?;
    let p = view.to_comp(pos);
    let (origin, dir) = match camera.projection {
        Projection::Perspective => (
            camera.position(),
            camera.unproject(p, 1., size) - camera.position(),
        ),
        Projection::Orthographic { .. } => (camera.unproject(p, -1e7, size), camera.direction()),
    };
    if let Some(hit) = bae_render::model::surface::pick(
        cx.stage,
        comp,
        &|p| {
            crate::import::asset_files(common::project_place(cx.resources).as_deref())
                .file(&cx.stage.prim(p)?)
                .ok()
                .flatten()
        },
        origin,
        dir,
    ) {
        return Some((hit.layer, hit.object));
    }
    comp.layers
        .iter()
        .filter(|l| l.visible && l.mesh.is_none())
        .filter_map(|l| {
            let p = view.project(l.world_matrix.w_axis.truncate(), true)?;
            let d = p.distance(pos);
            (d < 9.).then_some((d, l.path.clone()))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, path)| (path, None))
}

pub(crate) fn select(
    ui: &Ui,
    resp: &Response,
    cx: &bae_ui::PanelContext<'_>,
    comp: &EvaluatedComp,
    view: &View,
) -> Option<egui::CursorIcon> {
    let ctx = ui.ctx();
    let id = resp.id.with("blend.selection");
    let (mut state, edit, block, mut action) = ctx.data_mut(|d| {
        (
            d.remove_temp::<Selection>(id).unwrap_or_default(),
            d.get_temp::<bool>(Id::new("blend.mesh"))
                .unwrap_or_default(),
            d.get_temp::<bool>(Id::new("blend.block_click"))
                .unwrap_or_default(),
            d.get_temp::<Action>(Id::new("blend.select")),
        )
    });
    ctx.data_mut(|d| d.remove::<Action>(Id::new("blend.select")));
    let session = common::session(cx.resources);
    let mut selected = session.lock().selected_layers.clone();
    let mut parts = objects::Selection::get(ctx);
    if parts.layer.as_ref().is_some_and(|l| !selected.contains(l)) {
        parts = objects::Selection::default();
        parts.clone().save(ctx);
    }
    let (mouse, mods, down, release, now) = ui.input(|i| {
        (
            i.pointer.interact_pos(),
            i.modifiers,
            i.pointer.primary_down(),
            i.pointer.primary_released(),
            i.time,
        )
    });
    if block {
        state.start = None;
        state.armed = false;
        state.ignore_release = down;
    }
    if action == Some(Action::SelectAll) {
        if state.last_all.is_some_and(|t| now - t < 0.32) {
            action = Some(Action::Deselect);
            state.last_all = None;
        } else {
            state.last_all = Some(now);
        }
    }
    if action == Some(Action::Box) {
        state.armed = true;
    }
    if state.armed
        && ui.input(|i| i.key_pressed(egui::Key::Escape) || i.pointer.secondary_pressed())
    {
        state.armed = false;
        state.start = None;
    }
    let owns = edit || scene::shelf(ctx) == 0 || state.armed;
    let enabled = owns && !block && !state.ignore_release;
    if enabled && resp.drag_started_by(egui::PointerButton::Primary) {
        state.start = ui.input(|i| i.pointer.press_origin());
    }
    let marquee = state
        .start
        .zip(mouse)
        .map(|(a, b)| Rect::from_two_pos(a, b));
    if let Some(r) = marquee {
        ui.painter_at(resp.rect).rect_stroke(
            r,
            0.,
            Stroke::new(1., egui::Color32::WHITE),
            egui::StrokeKind::Inside,
        );
    }
    let area = marquee.filter(|_| release);
    let click = mouse.filter(|_| enabled && resp.clicked_by(egui::PointerButton::Primary));
    if release || !down {
        state.start = None;
        state.ignore_release = false;
    }
    if area.is_some() || click.is_some() {
        state.armed = false;
    }
    let subtract = mods.ctrl || mods.command;
    if !edit {
        let objects = || {
            comp.layers
                .iter()
                .filter(|l| l.visible && !query::is_locked(cx.stage, &l.path))
        };
        if matches!(
            action,
            Some(Action::SelectAll | Action::Invert | Action::Deselect)
        ) {
            parts = objects::Selection::default();
            selected = objects()
                .filter(|l| {
                    action == Some(Action::SelectAll)
                        || (action == Some(Action::Invert) && !selected.contains(&l.path))
                })
                .map(|l| l.path.clone())
                .collect();
        } else if let Some(area) = area {
            if !mods.shift && !subtract {
                selected.clear();
                parts = objects::Selection::default();
            }
            for l in objects() {
                if let Some(model) = objects::model(cx, &l.path) {
                    let matrix = l.world_matrix * model.layer_matrix();
                    for (node, item) in model
                        .objects
                        .nodes
                        .iter()
                        .zip(objects::state(&model, l, cx.stage))
                    {
                        if item.hidden || node.parts.is_empty() {
                            continue;
                        }
                        let [lo, hi] = node.bounds.map(|p| DVec3::from_array(p.map(f64::from)));
                        let point = (matrix * item.world).transform_point3((lo + hi) * 0.5);
                        if view.project(point, true).is_some_and(|p| area.contains(p))
                            && parts.for_layer(&l.path).contains(&node.key) == subtract
                        {
                            parts.toggle(&l.path, node.key.clone(), true);
                        }
                    }
                    if parts.layer.as_ref() == Some(&l.path) {
                        selected.retain(|p| *p != l.path);
                        if !parts.keys.is_empty() {
                            selected.insert(0, l.path.clone())
                        }
                    }
                    continue;
                }
                if view
                    .project(l.world_matrix.w_axis.truncate(), true)
                    .is_some_and(|p| area.contains(p))
                {
                    selected.retain(|p| *p != l.path);
                    if !subtract {
                        selected.push(l.path.clone());
                    }
                }
            }
        } else if let Some(pos) = click {
            let picked = hit(cx, comp, view, pos).filter(|(p, _)| !query::is_locked(cx.stage, p));
            if !mods.shift {
                selected.clear();
                parts = objects::Selection::default();
            }
            if let Some((path, Some(key))) = &picked {
                parts.toggle(path, key.clone(), mods.shift);
                selected.retain(|p| p != path);
                if !parts.keys.is_empty() {
                    selected.insert(0, path.clone())
                }
            } else if let Some((path, None)) = picked {
                let toggle = mods.shift && selected.first() == Some(&path);
                selected.retain(|p| *p != path);
                if !toggle {
                    selected.insert(0, path);
                }
            }
        }
        if click.is_some() || area.is_some() || action.is_some() {
            parts.clone().save(ctx);
        }
        let mut s = session.lock();
        if s.selected_layers != selected {
            s.selected_layers = selected.clone();
            s.selected_keys.clear();
            ctx.request_repaint();
        }
    }
    ctx.data_mut(|d| d.remove::<(DVec3, f64)>(Id::new("blend.object_focus")));
    if let Some(layer) = selected.first().and_then(|path| comp.layer(path)) {
        let world = layer.world_matrix;
        let parent = layer
            .parent
            .map_or(DMat4::IDENTITY, |p| comp.layers[p].world_matrix);
        let mut target = Target {
            origin: world.w_axis.truncate(),
            parent,
            world,
            vertices: None,
            objects: None,
        };
        if !edit {
            let bounds = objects::target(cx, layer, &parts, &mut target).or_else(|| {
                let mesh = bae_render::model::shapes::cached(layer.mesh.as_ref()?)?;
                let [lo, hi] = mesh.bounds().map(|p| DVec3::from_array(p.map(f64::from)));
                let half = (hi - lo) * 0.5;
                let extent = world.x_axis.truncate().abs() * half.x
                    + world.y_axis.truncate().abs() * half.y
                    + world.z_axis.truncate().abs() * half.z;
                Some((
                    world.transform_point3((lo + hi) * 0.5),
                    extent.max_element(),
                ))
            });
            if let Some(bounds) = bounds {
                ctx.data_mut(|d| d.insert_temp(Id::new("blend.object_focus"), bounds));
            }
        }
        if edit
            && let Some(shape) = &layer.mesh
            && let Some(model) = bae_render::model::shapes::cached(shape)
        {
            let part = &model.parts[0];
            let to_world =
                |p: [f32; 3]| world.transform_point3(DVec3::from_array(p.map(f64::from)));
            let pixels: Vec<_> = part
                .positions
                .iter()
                .map(|p| view.project(to_world(*p), true))
                .collect();
            state.vertices.resize(pixels.len(), true);
            let near = click.and_then(|mouse| {
                let camera = view.camera?.0;
                pixels
                    .iter()
                    .enumerate()
                    .filter_map(|(i, p)| {
                        let distance = (*p)?.distance(mouse);
                        let depth = camera
                            .view()
                            .transform_point3(to_world(part.positions[i]))
                            .z;
                        (distance <= 9.).then_some((distance, depth, part.positions[i]))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)))
                    .map(|v| v.2)
            });
            let painter = ui.painter_at(resp.rect);
            for t in part.indices.as_chunks::<3>().0 {
                for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                    if let (Some(a), Some(b)) = (pixels[a as usize], pixels[b as usize]) {
                        painter.line_segment([a, b], Stroke::new(1., theme::TEXT_DIM));
                    }
                }
            }
            let mut sum = DVec3::ZERO;
            let mut count = 0;
            for (i, chosen) in state.vertices.iter_mut().enumerate() {
                match action {
                    Some(Action::SelectAll) => *chosen = true,
                    Some(Action::Deselect) => *chosen = false,
                    Some(Action::Invert) => *chosen = !*chosen,
                    _ if click.is_some() => {
                        if near == Some(part.positions[i]) {
                            *chosen = !mods.shift || !*chosen;
                        } else if !mods.shift {
                            *chosen = false;
                        }
                    }
                    _ if area.is_some() => {
                        if pixels[i].zip(area).is_some_and(|(p, r)| r.contains(p)) {
                            *chosen = !subtract;
                        } else if !mods.shift && !subtract {
                            *chosen = false;
                        }
                    }
                    _ => {}
                }
                if let Some(p) = pixels[i] {
                    painter.circle_filled(p, 3., if *chosen { theme::ORANGE } else { theme::TOP });
                }
                if *chosen {
                    sum += to_world(part.positions[i]);
                    count += 1;
                }
            }
            if count != 0 && world.inverse().is_finite() {
                target.origin = sum / f64::from(count);
                target.parent = DMat4::IDENTITY;
                target.vertices = Some(Vertices {
                    original: model,
                    selected: state.vertices.clone(),
                    offsets: shape.vertex_offsets.clone(),
                });
            }
        }
        ctx.data_mut(|d| d.insert_temp(Id::new(("blend.target", &layer.path)), target));
    }
    #[cfg(feature = "preview-tour")]
    if ctx.data(|d| d.get_temp::<String>(Id::new("tour.inspect")).is_some())
        && let Some((camera, _)) = view.camera
        && let Some(layer) = comp
            .layers
            .iter()
            .find(|l| l.mesh.is_some())
            .or_else(|| comp.layers.first())
    {
        let origin = view.project(layer.world_matrix.w_axis.truncate(), true);
        let imported=comp.layers.iter().find_map(|l| {
            let model=objects::model(cx,&l.path)?;
            let matrix=l.world_matrix*model.layer_matrix();
            let nodes=model.objects.nodes.iter().zip(objects::state(&model,l,cx.stage)).filter_map(|(node,item)| {
                if node.parts.is_empty(){return None}
                let [lo,hi]=node.bounds.map(|p| DVec3::from_array(p.map(f64::from)));
                let point=(matrix*item.world).transform_point3((lo+hi)*0.5);
                Some(serde_json::json!([node.key.path,view.project(point,true).map(|p|[p.x,p.y]),item.hidden]))
            }).take(12).collect::<Vec<_>>();
            Some(serde_json::json!({"nodes":nodes,"edits":l.objects,"selection":parts.for_layer(&l.path)}))
        });
        let probe = serde_json::json!({
            "imported":imported,
            "selected":selected, "edit":edit,
            "vertices":state.vertices.iter().filter(|v| **v).count(),
            "mesh":layer.path, "matrix":layer.world_matrix.to_cols_array(),
            "offsets":layer.mesh.as_ref().map(|m|m.vertex_offsets.len()),
            "camera":camera.world.to_cols_array(),
            "nav":super::navigation::inspect(ctx,view,comp),
            "ortho":matches!(camera.projection,Projection::Orthographic{..}),
            "origin":origin.map(|p| [p.x,p.y]),
            "body":[resp.rect.left(),resp.rect.top(),resp.rect.right(),resp.rect.bottom()]
        });
        ctx.data_mut(|d| d.insert_temp(Id::new("blend.probe"), probe));
    }
    let cursor = state.armed.then_some(egui::CursorIcon::Crosshair);
    ctx.data_mut(|d| d.insert_temp(id, state));
    cursor
}
