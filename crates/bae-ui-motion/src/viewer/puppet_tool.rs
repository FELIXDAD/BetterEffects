//! The Puppet tools in the Composition viewer (AE's Puppet Position, Starch
//! and Overlap Pin tools, Cmd/Ctrl+P): a click on a layer adds a pin there
//! (`puppet.add_pin`; the first pin adds the Puppet effect); a click on a pin
//! selects it (Shift: adds or removes it), a marquee dragged from off the
//! layer, or from anywhere with Alt/Option, selects the pins inside it (Shift
//! adds), Select All the others of the same kind, a drag moves the selected pins
//! together, previewed live, one undo step; Delete removes them. A selected
//! Bend or Advanced pin shows AE's ring: drag the ring to rotate, the square
//! on it to scale (live, one undo step). Cmd/Ctrl-dragging a pin records its
//! motion, and that of the others selected, as the comp time runs (Record
//! Options: speed, smoothing). The pins selected are their Timeline rows. The selected
//! layers' pins are drawn in AE's colours: yellow Position pins, red Starch,
//! blue Overlap; selected pins are filled. With other tools they show while
//! the effect or something in it is selected.

use bae_anim::glam::{DMat4, DVec2};
use bae_anim::puppet::{Pin, PinKind, Rig, point_at};
use bae_anim::{EvaluatedComp, EvaluatedEffect, EvaluatedLayer};
use bae_model::{PrimPath, PrimType, Stage, Time, Value};
use bae_motion::query;
use bae_ui::PanelContext;
use egui::{Color32, CursorIcon, Painter, Pos2, Rect, Response, Stroke, Ui};

use crate::render::View;
use crate::session::{Scrub, Session, SharedSession};
use crate::tools::Tool;

/// Pointer distance (points) that grabs a pin.
const HIT: f32 = 9.0;
/// The scale square must leave the rotation ring easy to grab.
const SCALE_HIT: f32 = 6.0;
/// Radius (points) of a Bend / Advanced pin's rotation ring.
const RING: f32 = 45.0;

/// The pin type a Puppet tool adds.
pub(crate) fn pin_type(tool: Tool) -> Option<&'static str> {
    Some(match tool {
        Tool::PuppetPosition => "position",
        Tool::PuppetStarch => "starch",
        Tool::PuppetBend => "bend",
        Tool::PuppetAdvanced => "advanced",
        Tool::PuppetOverlap => "overlap",
        _ => return None,
    })
}

/// The selected pins being dragged.
struct Drag {
    /// Where the press was (comp space).
    start: DVec2,
    /// Each pin, where it was (effect input pixels), comp → effect input space; the
    /// grabbed pin first.
    pins: Vec<(PrimPath, DVec2, DMat4)>,
}

impl Drag {
    /// Picks up the `selected` pins at `start` (comp space), `grabbed` first.
    fn new(start: DVec2, grabbed: &Handle, handles: &[Handle], selected: &[PrimPath]) -> Self {
        let others = handles.iter();
        let others =
            others.filter(|h| h.movable && h.pin != grabbed.pin && selected.contains(&h.pin));
        let pins = std::iter::once(grabbed).chain(others);
        Drag {
            start,
            pins: pins
                .map(|h| (h.pin.clone(), h.at, h.world.inverse()))
                .collect(),
        }
    }

    /// The pins' positions with the pointer at `c` (comp space): each moves
    /// by the pointer's move in its own layer's space.
    fn moved(&self, c: DVec2) -> Vec<(PrimPath, Value)> {
        let layer_of = |m: &DMat4, q: DVec2| m.transform_point3(q.extend(0.0)).truncate();
        let pins = self.pins.iter();
        pins.map(|(pin, at, m)| {
            let v = *at + layer_of(m, c) - layer_of(m, self.start);
            (pin.clone(), Value::Vec2(v.to_array()))
        })
        .collect()
    }
}

/// Pins being recorded (Cmd/Ctrl-drag, AE): comp time runs on from the current
/// time at the Record Options speed while the pointer moves them; releasing
/// writes their Position keyframes (one undo step).
struct Record {
    pins: Drag,
    /// Comp time and input time (seconds) of the press; the comp's end.
    from: Time,
    t0: f64,
    end: Time,
    options: crate::tools::PuppetRecord,
    /// Where the pointer was (comp space).
    samples: Vec<(Time, DVec2)>,
}

/// A Bend / Advanced pin's ring or square being dragged.
struct Turn {
    pin: PrimPath,
    centre: Pos2,
    /// Rotating (else scaling).
    rotate: bool,
    /// The pin's value and the pointer's angle / distance at the press.
    start: f64,
    from: f32,
}

#[derive(Default)]
pub(crate) struct PuppetState {
    drag: Option<Drag>,
    turn: Option<Turn>,
    /// A marquee dragged from off the layer: where it started and the pins
    /// selected before it (kept while Shift is down).
    marquee: Option<(Pos2, Vec<PrimPath>)>,
    record: Option<Record>,
    /// One topology per visible mesh, independent of the current pose.
    edges: Vec<MeshEdges>,
}

#[derive(Default)]
struct MeshEdges {
    rig: std::sync::Weak<Rig>,
    lines: Vec<[u32; 2]>,
}

impl MeshEdges {
    fn of(&mut self, rig: &std::sync::Arc<Rig>) -> &[[u32; 2]] {
        if self.rig.as_ptr() != std::sync::Arc::as_ptr(rig) {
            self.rig = std::sync::Arc::downgrade(rig);
            self.lines.clear();
            self.lines.reserve(rig.mesh.tris.len() * 3);
            for &[a, b, c] in &rig.mesh.tris {
                self.lines
                    .extend([(a, b), (b, c), (c, a)].map(|(i, j)| [i.min(j), i.max(j)]));
            }
            self.lines.sort_unstable();
            self.lines.dedup();
        }
        &self.lines
    }
}

fn is_pin(stage: &Stage, p: &PrimPath) -> bool {
    stage.prim(p).is_some_and(|v| v.is_a(&PrimType::PUPPET_PIN))
}

/// The selected pins: their Timeline rows are.
pub(crate) fn selected_pins(stage: &Stage, s: &Session) -> Vec<PrimPath> {
    let rows = s.selected_groups.iter();
    rows.filter_map(|id| crate::session::group_prim(id))
        .filter(|p| is_pin(stage, p))
        .collect()
}

/// Selects `pins` and no other group, property or keyframe.
fn select(stage: &Stage, s: &mut Session, pins: &[PrimPath]) {
    s.selected_groups = pins
        .iter()
        .filter_map(|p| Some(format!("{}#{p}", query::owning_layer(stage, p)?)))
        .collect();
    s.selected_props.clear();
    s.selected_keys.clear();
    s.selected_effects.clear();
}

/// Select All with pins selected (AE): all of their kinds under the same
/// effects. False with none.
pub(crate) fn select_all(stage: &Stage, s: &mut Session) -> bool {
    let selected = selected_pins(stage, s);
    let active = |p: &PrimPath| {
        let v = stage.prim(p)?;
        let effect = p.parent()?;
        let legacy = bae_motion::puppet::is_legacy(stage, &effect);
        let kind = PinKind::from_attrs(legacy, |attr| v.value(attr))?;
        Some((effect, kind.in_engine(legacy)))
    };
    let of: Vec<_> = selected.iter().filter_map(active).collect();
    let mut effects: Vec<PrimPath> = of.iter().map(|(e, _)| e.clone()).collect();
    effects.dedup();
    let all: Vec<PrimPath> = effects
        .iter()
        .flat_map(|e| bae_motion::puppet::pins_of(stage, e))
        .filter(|p| active(p).is_some_and(|kind| of.contains(&kind)))
        .collect();
    if all.is_empty() {
        return false;
    }
    select(stage, s, &all);
    true
}

/// Delete: removes the selected pins (one undo step); `false` with none, or
/// with keyframes or other groups selected.
pub(crate) fn delete_selected(cx: &mut PanelContext<'_>, session: &SharedSession) -> bool {
    let pins = {
        let s = session.lock();
        let pins = selected_pins(cx.stage, &s);
        if !s.selected_keys.is_empty() || pins.len() < s.selected_groups.len() {
            return false;
        }
        pins
    };
    if pins.is_empty() {
        return false;
    }
    select(cx.stage, &mut session.lock(), &[]);
    cx.invoke_with("puppet.delete_pins", serde_json::json!({ "pins": pins }));
    true
}

struct Handle {
    pin: PrimPath,
    /// A Bend or automatic Starch pin has no editable Position.
    movable: bool,
    /// Overlap and Legacy Starch locate regions on the original mesh.
    region: bool,
    /// Bend or Advanced: rotation (degrees) and scale (percent).
    turn: Option<(f64, f64)>,
    world: DMat4,
    /// Layer pixels.
    at: DVec2,
    pos: Pos2,
    color: Color32,
}

fn color(kind: &str) -> Color32 {
    match kind {
        "starch" => Color32::RED,
        "overlap" => Color32::BLUE,
        "bend" => Color32::from_rgb(159, 103, 20),
        "advanced" => Color32::from_rgb(127, 209, 119),
        _ => Color32::YELLOW,
    }
}

/// The pins of the `selected` layers' Puppet effects.
fn handles(
    selected: &[PrimPath],
    comp: &EvaluatedComp,
    view: &View,
    tool: Tool,
    painter: &Painter,
    only: Option<&[PrimPath]>,
) -> Vec<Handle> {
    let mut out = Vec::new();
    if matches!(only, Some([])) {
        return out;
    }
    for layer in crate::common::layers_in(comp, selected) {
        for e in layer
            .effects
            .iter()
            .filter(|e| e.match_name == bae_render::puppet::PUPPET_EFFECT)
        {
            if only.is_some_and(|paths| {
                !paths
                    .iter()
                    .any(|p| p == &e.path || p.parent().as_ref() == Some(&e.path))
            }) {
                continue;
            }
            let legacy = e
                .param(bae_effects::effects::puppet::ENGINE)
                .and_then(Value::as_f64)
                == Some(1.);
            let world = layer.effect_to_comp();
            let active_region = match tool {
                Tool::PuppetOverlap => Some(PinKind::Overlap),
                Tool::PuppetStarch if legacy => Some(PinKind::Starch),
                _ => None,
            };
            let positions = std::cell::OnceCell::new();
            let mut next = 0;
            for pin in e
                .children
                .iter()
                .filter(|c| c.prim_type.as_ref() == Some(&PrimType::PUPPET_PIN))
            {
                let Some(kind) = PinKind::from_attrs(legacy, |attr| pin.get(attr)) else {
                    continue;
                };
                let kind = kind.in_engine(legacy);
                // Keep the index in sync with puppet::pins for unbound pins.
                let index = next;
                let bound = !kind.deforms() || pin.get("rest").is_some();
                next += usize::from(bound);
                let region = kind == PinKind::Overlap || (legacy && kind == PinKind::Starch);
                let color = color(kind.token());
                if pin_type(tool).is_some() && region && active_region != Some(kind) {
                    continue;
                }
                let point = |name| match pin.get(name) {
                    Some(Value::Vec2(v)) => Some(DVec2::from_array(*v)),
                    _ => None,
                };
                let Some(mut at) = point("position") else {
                    continue;
                };
                let movable = !kind.follows();
                if active_region.is_some() && !region {
                    // Reference marks belong to the original outline and
                    // cannot intercept a click meant to create a region.
                    let p = world.transform_point3(point("rest").unwrap_or(at).extend(0.));
                    let c = view.to_screen(p.truncate());
                    for dx in [-3., 3.] {
                        let d = egui::vec2(dx, 3.);
                        painter.line_segment([c - d, c + d], Stroke::new(1.5, color));
                    }
                    continue;
                }
                if !movable && bound {
                    let solved = positions.get_or_init(|| {
                        let Some(bounds) = mesh_bounds(comp, layer) else {
                            return Vec::new();
                        };
                        let (rig, pins, refinement) = bound_rig(e, bounds);
                        rig.pin_positions(&pins, refinement)
                    });
                    if let Some(p) = solved.get(index) {
                        at = *p;
                    }
                }
                let w = world.transform_point3(at.extend(0.));
                let turn = (!legacy && kind.turns()).then(|| {
                    (
                        pin.f64("rotation").unwrap_or(0.0),
                        pin.f64("scale").unwrap_or(100.0),
                    )
                });
                out.push(Handle {
                    pin: pin.path.clone(),
                    movable,
                    region,
                    turn,
                    world,
                    at,
                    pos: view.to_screen(w.truncate()),
                    color,
                });
            }
        }
    }
    out
}

/// Shows (`commit` false) or commits the pins' new `attr` values: one value drag
/// with the others as its peers, one `attr.set_many` at the end (one undo
/// step), a keyframe at `now` where Position is animated.
pub(crate) fn edit_pins(
    cx: &mut PanelContext<'_>,
    session: &SharedSession,
    attr: &str,
    values: &[(PrimPath, Value)],
    now: Time,
    commit: bool,
) {
    let Some(((pin, value), peers)) = values.split_first() else {
        return;
    };
    let auto_key = session.lock().auto_key;
    session.lock().scrub = Some(Scrub {
        auto_key,
        path: pin.clone(),
        attr: attr.to_owned(),
        value: value.clone(),
        peers: peers.to_vec(),
        time: now,
        committed: commit.then(|| (cx.stage.revision(), std::time::Instant::now())),
    });
    if commit {
        let edits: Vec<serde_json::Value> = values
            .iter()
            .map(|(p, v)| {
                serde_json::json!({
                    "path": p,
                    "attr": attr,
                    "time": query::to_key_time(cx.stage, p, now),
                    "value": v,
                })
            })
            .collect();
        cx.invoke_with("attr.set_many", serde_json::json!({ "edits": edits }));
    }
}

/// Stores the outlines the renderer traced for Puppet effects that have none
/// yet (AE's Create Puppet Mesh): from then on every render builds the same
/// mesh.
fn store_traces(ui: &Ui, cx: &mut PanelContext<'_>, comp: &EvaluatedComp) {
    use bae_effects::effects::puppet::{OUTLINES, take_trace, tracing};
    for e in comp
        .layers
        .iter()
        .flat_map(|l| &l.effects)
        .filter(|e| e.match_name == bae_render::puppet::PUPPET_EFFECT)
    {
        // A project from AE brings its own.
        let stored = match e.param(OUTLINES) {
            Some(Value::FloatList(f)) => !f.is_empty(),
            Some(Value::Bytes(b)) => !b.is_empty(),
            _ => false,
        };
        if !stored && let Some(outlines) = take_trace(&e.path) {
            // No step of its own: undoing the pin takes it along.
            let mut params = serde_json::json!({ "effect": e.path, "outlines": outlines });
            params[bae_model::BY_ITSELF] = true.into();
            cx.invoke_with("puppet.set_mesh", params);
        }
    }
    if tracing() {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(50));
    }
}

/// What the frame did: whether it owns the pointer and the cursor to show.
pub(crate) struct PuppetFrame {
    pub owns: bool,
    pub cursor: Option<CursorIcon>,
}

/// A Puppet effect's mesh at the frame.
struct Posed {
    rig: std::sync::Arc<Rig>,
    pins: Vec<Pin>,
    legacy: bool,
    /// Where its vertices are (effect input pixels).
    to: Vec<DVec2>,
}

fn mesh_bounds(comp: &EvaluatedComp, layer: &EvaluatedLayer) -> Option<bae_render::IRect> {
    let (min, max) = crate::render::effect_bounds(comp, layer)?;
    Some(bae_render::IRect::new(
        min.x.floor() as i32,
        min.y.floor() as i32,
        max.x.ceil() as i32,
        max.y.ceil() as i32,
    ))
}

fn bound_rig(
    e: &EvaluatedEffect,
    bounds: bae_render::IRect,
) -> (std::sync::Arc<Rig>, Vec<Pin>, f64) {
    use bae_effects::effects::puppet::{DENSITY, EXPANSION, REFINEMENT, rig};
    let num = |id: u32, d: f64| e.param(id).and_then(Value::as_f64).unwrap_or(d);
    let pins = bae_anim::puppet::effect_pins(e);
    let rig = rig(
        &pins,
        bounds,
        |id| e.param(id),
        num(DENSITY, 10.0),
        num(EXPANSION, 3.0),
    );
    (rig, pins, num(REFINEMENT, 20.0))
}

/// The meshes of a layer's Puppet effects.
fn meshes(comp: &EvaluatedComp, layer: &EvaluatedLayer) -> Vec<Posed> {
    use bae_effects::effects::puppet::ENGINE;
    let Some(bounds) = mesh_bounds(comp, layer) else {
        return Vec::new();
    };
    let puppets = layer.effects.iter();
    puppets
        .filter(|e| e.match_name == bae_render::puppet::PUPPET_EFFECT)
        .map(|e| {
            let (rig, pins, refinement) = bound_rig(e, bounds);
            Posed {
                to: rig.pose(&pins, refinement),
                legacy: e.param(ENGINE).and_then(Value::as_f64) == Some(1.0),
                rig,
                pins,
            }
        })
        .collect()
}

/// Mesh ▸ Show: the `selected` layers' Puppet meshes, deformed by their pins.
fn paint_meshes(
    edges: &mut Vec<MeshEdges>,
    stage: &Stage,
    selected: &[PrimPath],
    comp: &EvaluatedComp,
    view: &View,
    painter: &Painter,
) {
    let mut visible = 0;
    for layer in crate::common::layers_in(comp, selected) {
        for mesh in meshes(comp, layer) {
            if mesh.pins.is_empty() {
                continue;
            }
            let stroke = Stroke::new(1.0, super::layer_label_color(stage, &layer.path));
            let world = layer.effect_to_comp();
            let at: Vec<Pos2> = mesh
                .to
                .into_iter()
                .map(|p| {
                    let w = world.transform_point3(p.extend(0.0));
                    view.to_screen(DVec2::new(w.x, w.y))
                })
                .collect();
            // Draw shared edges once. Double strokes make the diagonal edges
            // heavier than the outline, particularly on a high-density mesh.
            if visible == edges.len() {
                edges.push(MeshEdges::default());
            }
            for &[a, b] in edges[visible].of(&mesh.rig) {
                painter.line_segment([at[a as usize], at[b as usize]], stroke);
            }
            visible += 1;
        }
    }
    edges.truncate(visible);
}

/// With the Overlap tool, and the Starch tool on a Legacy effect (AE): the
/// layer's outline as it rests, where these pins go, and what each pin of the
/// `kind` reaches, light where it brings the layer to the front, dark where it
/// puts it behind.
fn paint_reach(
    selected: &[PrimPath],
    comp: &EvaluatedComp,
    view: &View,
    painter: &Painter,
    kind: &str,
) {
    if !matches!(kind, "starch" | "overlap") {
        return;
    }
    let grey = Stroke::new(1.0, Color32::from_gray(170));
    for layer in crate::common::layers_in(comp, selected) {
        if kind == "starch"
            && !layer.effects.iter().any(|e| {
                e.match_name == bae_render::puppet::PUPPET_EFFECT
                    && e.param(bae_effects::effects::puppet::ENGINE)
                        .and_then(Value::as_f64)
                        == Some(1.)
            })
        {
            continue;
        }
        for posed in meshes(comp, layer) {
            if kind != "overlap" && !(kind == "starch" && posed.legacy) {
                continue;
            }
            let mesh = &posed.rig.mesh;
            let at = |v: u32| {
                let p = mesh.rest[v as usize].extend(0.0);
                let w = layer.effect_to_comp().transform_point3(p);
                view.to_screen(DVec2::new(w.x, w.y))
            };
            let mut fill = egui::Mesh::default();
            for pin in posed.pins.iter().filter(|p| p.kind.token() == kind) {
                let strength = if kind == "starch" { 50.0 } else { pin.in_front };
                let alpha = (strength.abs() / 100.0 * 160.0 + 40.0).min(200.0) as u8;
                let color = match strength {
                    0.0 => continue,
                    s if s > 0.0 => Color32::from_white_alpha(alpha),
                    _ => Color32::from_black_alpha(alpha),
                };
                for t in mesh.reached(pin.position, pin.extent) {
                    let from = fill.vertices.len() as u32;
                    for v in mesh.tris[t] {
                        fill.colored_vertex(at(v), color);
                    }
                    fill.add_triangle(from, from + 1, from + 2);
                }
            }
            painter.add(fill);
            for [a, b] in mesh.outline() {
                painter.line_segment([at(a), at(b)], grey);
            }
        }
    }
}

/// Where a click at `pos` puts a pin of `kind`: the layer, the place in its
/// effect's pixels and the point of the undeformed layer that shows there. A
/// selected layer comes before the ones over it, and where its mesh is counts,
/// not where the layer was.
fn target(
    cx: &PanelContext<'_>,
    comp: &EvaluatedComp,
    view: &View,
    pos: Pos2,
    kind: &str,
    selected: &[PrimPath],
) -> Option<(PrimPath, DVec2, DVec2)> {
    let c = view.to_comp(pos);
    let under: Vec<PrimPath> = super::select_tool::layers_at(cx.stage, comp, view, pos).collect();
    // The meshes the pins would go on. With one selected a click beside it is
    // not for the layers behind.
    let mut chosen = Vec::new();
    for layer in crate::common::layers_in(comp, selected) {
        if layer.visible && !query::is_locked(cx.stage, &layer.path) {
            chosen.push((layer, meshes(comp, layer).into_iter().next()));
        }
    }
    let pinned = |m: &Posed| m.pins.iter().any(|p| p.kind.deforms());
    if !chosen.iter().any(|(_, m)| m.as_ref().is_some_and(pinned)) {
        let others = under.iter().filter(|l| !selected.contains(l));
        let others = others.filter_map(|l| comp.layer(l));
        chosen.extend(others.map(|l| (l, meshes(comp, l).into_iter().next())));
    }
    chosen.into_iter().find_map(|(layer, mesh)| {
        let to_effect = layer.effect_to_comp().inverse();
        let at = to_effect.transform_point3(c.extend(0.0)).truncate();
        // Overlap pins, and the Legacy engine's Starch pins, go on the layer
        // as it rests.
        let moved = mesh.filter(|m| match kind {
            "overlap" => false,
            "starch" => !m.legacy && pinned(m),
            _ => pinned(m),
        });
        let rest = match moved {
            Some(m) => {
                let order = m.rig.drawing_order(&m.pins);
                point_at(&m.rig.mesh, &m.to, &order, at)?
            }
            None => under.contains(&layer.path).then_some(at)?,
        };
        at.is_finite().then(|| (layer.path.clone(), at, rest))
    })
}

/// One frame of the Puppet tools over `comp` seen through `view`, showing
/// the pins of `selected` (the Composition viewer: the selected layers; the
/// Layer panel: its layer).
#[allow(clippy::too_many_arguments)]
pub(crate) fn frame(
    state: &mut PuppetState,
    ui: &Ui,
    resp: &Response,
    cx: &mut PanelContext<'_>,
    session: &SharedSession,
    comp: &EvaluatedComp,
    view: &View,
    tool: Tool,
    painter: &Painter,
    now: Time,
    selected: &[PrimPath],
) -> PuppetFrame {
    store_traces(ui, cx, comp);
    let show_mesh = crate::tools::shared(cx.resources)
        .lock()
        .options
        .puppet_show_mesh;
    if show_mesh && pin_type(tool).is_some() {
        paint_meshes(&mut state.edges, cx.stage, selected, comp, view, painter);
    } else if !state.edges.is_empty() && !state.record.as_ref().is_some_and(|r| r.options.show_mesh)
    {
        state.edges.clear();
    }
    if let Some(kind @ ("starch" | "overlap")) = pin_type(tool) {
        paint_reach(selected, comp, view, painter, kind);
    }
    let only = pin_type(tool).is_none().then(|| {
        // AE: with other tools only while the effect, a pin or one of their
        // properties is selected.
        let s = session.lock();
        let groups = s.selected_groups.iter();
        groups
            .filter_map(|id| crate::session::group_prim(id))
            .chain(s.selected_effects.iter().cloned())
            .chain(s.selected_props.iter().map(|(p, _)| p.clone()))
            .collect::<Vec<_>>()
    });
    let handles = handles(selected, comp, view, tool, painter, only.as_deref());
    let mut picked = selected_pins(cx.stage, &session.lock());
    picked.retain(|p| handles.iter().any(|h| h.pin == *p));
    let before = picked.clone();
    for h in &handles {
        let fill = if picked.contains(&h.pin) {
            h.color
        } else {
            Color32::TRANSPARENT
        };
        // AE 26.2.1: ten screen pixels across at both 50% and 100%.
        super::overlay::handle_dot(painter, h.pos, 5.0, Color32::TRANSPARENT);
        painter.circle(h.pos, 4.0, fill, Stroke::new(2.0, h.color));
    }
    // The ring of the one selected Bend / Advanced pin, its square at the
    // pin's rotation.
    let ringed = match &picked[..] {
        [one] => handles.iter().find(|h| h.pin == *one && h.turn.is_some()),
        _ => None,
    };
    let square = ringed.map(|h| {
        let (rotation, _) = h.turn.unwrap_or_default();
        let a = rotation.to_radians() as f32;
        h.pos + egui::vec2(a.sin(), -a.cos()) * RING
    });
    if let (Some(h), Some(sq)) = (ringed, square) {
        painter.circle_stroke(h.pos, RING, Stroke::new(1.0, h.color));
        painter.rect_stroke(
            egui::Rect::from_center_size(sq, egui::vec2(10., 10.)),
            0.,
            Stroke::new(1., h.color),
            egui::StrokeKind::Middle,
        );
    }
    let mut out = PuppetFrame {
        owns: state.drag.is_some() || state.turn.is_some() || state.record.is_some(),
        cursor: None,
    };
    let kind = pin_type(tool);
    let selecting = kind.is_none() && tool == Tool::Selection;
    if kind.is_none() && !selecting {
        state.drag = None;
        state.turn = None;
        state.record = None;
        state.marquee = None;
        return out;
    }
    if kind.is_some() {
        out.owns = true;
    } else {
        state.record = None;
        state.marquee = None;
    }
    let near = |p: Pos2| {
        handles
            .iter()
            .filter(|h| h.pos.distance(p) <= HIT)
            .min_by(|a, b| a.pos.distance(p).total_cmp(&b.pos.distance(p)))
    };
    let pressed = ui.input(|i| i.pointer.primary_pressed()) && resp.hovered();
    let origin = ui.input(|i| i.pointer.press_origin());
    let marquee = kind.is_some() && ui.input(|i| i.modifiers.alt && !i.modifiers.command);
    // Alt/Option: a marquee from anywhere (AE).
    if pressed
        && marquee
        && let Some(p) = origin
    {
        state.marquee = Some((p, picked.clone()));
    }
    let pressed = pressed && !marquee;
    // The ring and its square come before the pins.
    if state.drag.is_none()
        && state.turn.is_none()
        && pressed
        && let (Some(p), Some(h), Some(sq)) = (origin, ringed, square)
    {
        let (rotation, scale) = h.turn.unwrap_or((0.0, 100.0));
        let d = p - h.pos;
        if p.distance(sq) <= SCALE_HIT {
            state.turn = Some(Turn {
                pin: h.pin.clone(),
                centre: h.pos,
                rotate: false,
                start: scale,
                from: d.length().max(1.0),
            });
            out.owns = true;
        } else if (d.length() - RING).abs() <= 4.0 {
            state.turn = Some(Turn {
                pin: h.pin.clone(),
                centre: h.pos,
                rotate: true,
                start: rotation,
                from: d.y.atan2(d.x),
            });
            out.owns = true;
        }
    }
    // Cmd/Ctrl-drag a pin: record its motion (AE).
    if kind.is_some()
        && state.drag.is_none()
        && state.turn.is_none()
        && state.record.is_none()
        && pressed
        && ui.input(|i| i.modifiers.command)
        && let Some(p) = origin
        && let Some(h) = near(p)
        && h.movable
        && !h.region
        && let Some(info) = query::comp_info(cx.stage, &comp.path)
    {
        session.lock().stop();
        if !picked.contains(&h.pin) {
            picked = vec![h.pin.clone()];
        }
        let options = crate::tools::shared(cx.resources)
            .lock()
            .options
            .puppet_record;
        state.record = Some(Record {
            pins: Drag::new(view.to_comp(p), h, &handles, &picked),
            from: now,
            t0: ui.input(|i| i.time),
            end: info.duration,
            options,
            samples: Vec::new(),
        });
    }
    if state.drag.is_none()
        && state.turn.is_none()
        && state.record.is_none()
        && pressed
        && let Some(p) = origin
    {
        let shift = ui.input(|i| i.modifiers.shift);
        if let Some(h) = near(p) {
            out.owns = true;
            let on = picked.contains(&h.pin);
            if shift && on {
                picked.retain(|s| *s != h.pin);
            } else if shift {
                picked.push(h.pin.clone());
            } else if !on {
                picked = vec![h.pin.clone()];
            }
            if h.movable && picked.contains(&h.pin) {
                state.drag = Some(Drag::new(view.to_comp(p), h, &handles, &picked));
            }
        } else if let Some(kind) = kind {
            if let Some((layer, at, rest)) = target(cx, comp, view, p, kind, selected) {
                let effect = bae_motion::puppet::effect_on(cx.stage, &layer);
                if matches!(kind, "bend" | "advanced")
                    && effect
                        .as_ref()
                        .is_some_and(|e| bae_motion::puppet::is_legacy(cx.stage, e))
                {
                    use bae_ui::tr;
                    crate::dialogs::alert(
                        cx,
                        tr("Puppet"),
                        tr("Switch to the Advanced Puppet engine to use Bend or Advanced pins.")
                            .to_owned(),
                    );
                    out.owns = true;
                    return out;
                }
                // A new pin where the click is on the layer.
                {
                    let first = effect.and_then(|effect| {
                        bae_motion::puppet::pins_of(cx.stage, &effect)
                            .into_iter()
                            .next()
                    });
                    let mut s = session.lock();
                    s.selected_layers = vec![layer.clone()];
                    s.expect(crate::session::Pending::NewPin {
                        layer: layer.clone(),
                        first,
                    });
                }
                picked.clear();
                let o = {
                    let tools = crate::tools::shared(cx.resources);
                    tools.lock().options.clone()
                };
                let extent = match kind {
                    "overlap" => o.puppet_overlap_extent,
                    _ => o.puppet_starch_extent,
                };
                cx.invoke_with(
                    "puppet.add_pin",
                    serde_json::json!({
                        "layer": layer,
                        "pin_type": kind,
                        "at": [at.x, at.y],
                        "rest": [rest.x, rest.y],
                        "time": query::to_key_time(cx.stage, &layer, now),
                        "expansion": o.puppet_expansion,
                        "density": o.puppet_density,
                        "in_front": o.puppet_in_front,
                        "amount": o.puppet_starch_amount,
                        "extent": extent,
                    }),
                );
            } else {
                // Off the layer: a click deselects, a drag selects the pins in
                // its marquee (AE; Shift adds).
                state.marquee = Some((p, picked.clone()));
                if !shift {
                    picked.clear();
                }
            }
        }
    }
    let mut boxed = false;
    if let Some((from, base)) = &state.marquee
        && let Some(to) = resp.interact_pointer_pos().or(resp.hover_pos())
    {
        let r = Rect::from_two_pos(*from, to);
        let shift = ui.input(|i| i.modifiers.shift);
        picked = if shift { base.clone() } else { Vec::new() };
        for h in handles.iter().filter(|h| r.contains(h.pos)) {
            if !picked.contains(&h.pin) {
                picked.push(h.pin.clone());
            }
        }
        if r.area() > 0.0 {
            boxed = !ui.input(|i| i.pointer.primary_down());
            super::transform::paint_marquee(painter, r);
        }
        if !ui.input(|i| i.pointer.primary_down()) {
            state.marquee = None;
        }
    }
    if picked != before || boxed {
        let mut s = session.lock();
        select(cx.stage, &mut s, &picked);
        // AE's marquee selects the position properties too, unlike a click.
        if boxed {
            s.selected_props = picked
                .iter()
                .filter(|p| handles.iter().any(|h| h.pin == **p && h.movable))
                .map(|p| (p.clone(), "position".to_owned()))
                .collect();
        }
    }
    if let Some(r) = state.record.as_mut() {
        out.cursor = Some(CursorIcon::Grabbing);
        let (down, input_now) = ui.input(|i| (i.pointer.primary_down(), i.time));
        let t = r.from + Time::from_seconds((input_now - r.t0) * r.options.speed / 100.0);
        let t = t.min(r.end);
        if let Some(pos) = resp.interact_pointer_pos().or(resp.hover_pos()) {
            let c = view.to_comp(pos);
            r.samples.push((t, c));
            edit_pins(cx, session, "position", &r.pins.moved(c), t, false);
        }
        if let Some(info) = query::comp_info(cx.stage, &comp.path) {
            session.lock().set_time(&info, t);
        }
        if r.options.show_mesh && !show_mesh {
            paint_meshes(&mut state.edges, cx.stage, selected, comp, view, painter);
        }
        ui.ctx().request_repaint();
        if !down || t >= r.end {
            let r = state.record.take().expect("recording");
            session.lock().scrub = None;
            // Keyframes thinned by Smoothing, as Motion Sketch does.
            let edits: Vec<serde_json::Value> =
                super::motion_sketch::thin(&r.samples, r.options.smoothing)
                    .into_iter()
                    .flat_map(|i| {
                        let (t, c) = r.samples[i];
                        r.pins.moved(c).into_iter().map(move |pin| (t, pin))
                    })
                    .map(|(t, (pin, value))| {
                        serde_json::json!({
                            "time": query::to_key_time(cx.stage, &pin, t),
                            "path": pin,
                            "attr": "position",
                            "value": value,
                        })
                    })
                    .collect();
            if !edits.is_empty() {
                cx.invoke_with("attr.set_many", serde_json::json!({ "edits": edits }));
            }
        }
    }
    if let Some(t) = &state.turn {
        out.cursor = Some(CursorIcon::Grabbing);
        let released = !ui.input(|i| i.pointer.primary_down());
        let moved = resp.dragged() || resp.drag_stopped();
        if moved && let Some(p) = resp.interact_pointer_pos().or(resp.hover_pos()) {
            let d = p - t.centre;
            let (attr, value) = if t.rotate {
                // Clockwise on screen is positive, as AE's Rotation.
                let delta = f64::from(d.y.atan2(d.x) - t.from).to_degrees();
                ("rotation", t.start + delta)
            } else {
                ("scale", (t.start * f64::from(d.length() / t.from)).max(1.0))
            };
            let value = if ui.input(|i| i.modifiers.shift) {
                let step = if t.rotate { 15. } else { 5. };
                let snapped = (value / step).round() * step;
                if t.rotate { snapped } else { snapped.max(step) }
            } else {
                value
            };
            let values = [(t.pin.clone(), Value::Float(value))];
            edit_pins(cx, session, attr, &values, now, released);
        }
        if released {
            state.turn = None;
        }
    }
    if let Some(d) = &state.drag {
        out.cursor = Some(CursorIcon::Move);
        let released = !ui.input(|i| i.pointer.primary_down());
        let moved = resp.dragged() || resp.drag_stopped();
        if moved && let Some(p) = resp.interact_pointer_pos().or(resp.hover_pos()) {
            let values = d.moved(view.to_comp(p));
            edit_pins(cx, session, "position", &values, now, released);
        } else if released && !ui.input(|i| i.modifiers.shift) {
            // A click on one of the pins selected leaves it alone selected.
            let pin = d.pins[0].0.clone();
            select(cx.stage, &mut session.lock(), &[pin]);
        }
        if released {
            state.drag = None;
        }
    } else if let Some(p) = resp.hover_pos()
        && near(p).is_some_and(|h| h.movable)
    {
        out.cursor = Some(CursorIcon::Move);
    }
    out
}

/// Tools ▸ Puppet ▸ Record Options…: AE's Puppet Record Options dialog.
pub(crate) fn record_options_ui(
    ctx: &egui::Context,
    cx: &PanelContext<'_>,
    r: &mut crate::tools::PuppetRecord,
) -> bool {
    use bae_ui::dialog::{self, Outcome};
    use bae_ui::tr;
    let id = egui::Id::new("bae-ui-motion.puppet-record-options");
    let shown = dialog::window(ctx, id, tr("Puppet Record Options"), |ui| {
        ui.set_width(280.0);
        ui.horizontal(|ui| {
            ui.label(tr("Speed:"));
            crate::dialogs::fields::number(ui, &mut r.speed, 1.0..=1000.0, 0, "", tr("Speed:"));
            ui.label("%");
        });
        ui.horizontal(|ui| {
            ui.label(tr("Smoothing:"));
            crate::dialogs::fields::number(
                ui,
                &mut r.smoothing,
                0.0..=100.0,
                0,
                "",
                tr("Smoothing:"),
            );
        });
        bae_ui::widgets::checkbox(ui, &mut r.draft, tr("Use Draft Deformation"));
        bae_ui::widgets::checkbox(ui, &mut r.show_mesh, tr("Show Mesh"));
        ui.add_space(4.0);
        ui.label(tr(if cfg!(target_os = "macos") {
            "Command-drag pins to record animation."
        } else {
            "Ctrl-drag pins to record animation."
        }));
        ui.add_space(4.0);
        dialog::buttons(ui, true)
    });
    let outcome = match shown {
        Some(o) => o,
        None if dialog::closed_by_title_bar(ctx, id) => Outcome::Cancel,
        None => Outcome::None,
    };
    match outcome {
        Outcome::None => true,
        Outcome::Cancel => false,
        Outcome::Ok => {
            crate::tools::shared(cx.resources)
                .lock()
                .options
                .puppet_record = *r;
            false
        }
    }
}
