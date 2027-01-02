//! The dock always lays out the destination at its native size and handles input.
//! Only the paint list moves. The picture is a separate group of display quads
//! (one for a monitor, several for a tiled document), never a CPU screenshot.
use super::{Navigator, PanelId, leonardo};
use crate::{
    PanelContext,
    theme::{color, lerp},
};
use bae_model::{PrimPath, PrimType};
use egui::{
    Color32, Context, Id, Rect, Shape, Ui, Vec2,
    emath::TSTransform,
    epaint::ClippedShape,
    layers::{PaintList, ShapeIdx},
    vec2,
};

const DURATION: f32 = 0.38;
const ARRIVE: f32 = 0.31;
const FADE: f32 = 0.10;
const TOP: &str = "suite.header";
const BOTTOM: &str = "suite.pages";

pub(crate) struct Painted {
    pub panel: PanelId,
    pub rect: Rect,
    pub start: ShapeIdx,
    pub end: ShapeIdx,
}

pub fn mark(ui: &Ui) -> ShapeIdx {
    ui.ctx()
        .graphics(|g| g.get(ui.layer_id()).map_or(ShapeIdx(0), |l| l.next_idx()))
}

#[derive(Clone, Copy)]
struct Display {
    rect: Rect,
    start: usize,
    end: usize,
    ready: bool,
}

/// Mark only the artwork and its backing, excluding rulers, handles and text.
pub fn canvas(ui: &Ui, start: ShapeIdx, rect: Rect, ready: bool) {
    if rect.is_positive() && rect.is_finite() && super::enabled(ui.ctx()) {
        let display = Display {
            rect,
            start: start.0,
            end: mark(ui).0,
            ready,
        };
        ui.ctx()
            .data_mut(|d| d.insert_temp(Id::new("suite.display"), display));
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Source {
    #[default]
    Clip,
    Name,
    Bar,
    Viewer,
    Project,
}

#[derive(Clone)]
pub(super) struct Anchor {
    pub source: Source,
    pub path: PrimPath,
    pub rect: Rect,
}

impl Source {
    /// Resolve only the returning object, using this pass's scroll and zoom.
    pub fn wanted(self, ctx: &Context) -> Option<PrimPath> {
        ctx.data(|d| d.get_temp::<Anchor>(Id::new("suite.return")))
            .filter(|a| a.source == self)
            .map(|a| a.path)
    }

    pub fn locate(self, ctx: &Context, path: &PrimPath, rect: Rect) {
        if rect.is_finite() && rect.is_positive() && self.wanted(ctx).as_ref() == Some(path) {
            ctx.data_mut(|d| d.insert_temp(Id::new("suite.landing"), rect));
        }
    }

    pub fn open_project_item(
        ctx: &Context,
        cx: &mut PanelContext<'_>,
        path: &PrimPath,
        rect: Rect,
    ) -> bool {
        let Some(workspace) = super::workspace(ctx) else {
            return false;
        };
        let face = if let Some(face) = super::document_face(cx.stage, path) {
            face
        } else if workspace.starts_with("leonardo") || workspace == "edit" {
            if !cx.stage.prim(path).is_some_and(|p| p.is_a(&PrimType::COMP)) {
                return false;
            }
            "motion"
        } else {
            return false;
        };
        cx.invoke_with(
            "suite.enter",
            serde_json::json!({
                "path":path, "source":Source::Project, "face":face, "rect":super::bounds(rect)
            }),
        );
        true
    }
}

fn role(id: &PanelId) -> &str {
    match id.kind() {
        "composition" | "canvas" | "ps.canvas" | "edit_program" | "edit_source" | "layer" => {
            "viewer"
        }
        "project" | "edit_project" | "grade.pool" | "grade.stills" | "blend.objects"
        | "ai.layers" | "ps.layers" => "library",
        "timeline" | "edit_timeline" | "grade.clips" => "timeline",
        "properties"
        | "ai.properties"
        | "ps.properties"
        | "blend.properties"
        | "effect_controls"
        | "edit_effect_controls"
        | "grade.nodes" => "inspector",
        "ai.tools" | "ps.tools" | "edit_tools" => "tools",
        _ => id.as_str(),
    }
}

fn edge(r: Rect, area: Rect) -> Rect {
    let moves = [
        vec2(area.left() - r.right(), 0.),
        vec2(area.right() - r.left(), 0.),
        vec2(0., area.top() - r.bottom()),
        vec2(0., area.bottom() - r.top()),
    ];
    r.translate(
        moves
            .into_iter()
            .min_by(|a, b| a.length_sq().total_cmp(&b.length_sq()))
            .unwrap(),
    )
}

fn spring(time: f32) -> f32 {
    let s = time.clamp(0., 1.) * 7.;
    (1. - (1. + s) * (-s).exp()) / (1. - 8. * (-7f32).exp())
}

fn fade(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

#[derive(Clone, Copy, Default, PartialEq)]
struct Ink {
    icon: Color32,
    accent: Color32,
}

impl Ink {
    fn towards(self, next: Self, t: f32) -> Self {
        Self {
            icon: lerp(self.icon, next.icon, t),
            accent: lerp(self.accent, next.accent, t),
        }
    }

    fn apply(self, target: Self, shape: &mut Shape) {
        if self == target {
            return;
        }
        match shape {
            // Document colors, thumbnails and glyph atlases are not theme tokens.
            Shape::Mesh(mesh) if mesh.texture_id != egui::TextureId::default() => {}
            Shape::Text(_) => {}
            Shape::Vec(group) => group.iter_mut().for_each(|s| self.apply(target, s)),
            _ => egui::epaint::shape_transform::adjust_colors(shape, move |c| {
                if *c == self.icon {
                    *c = target.icon;
                } else if *c == self.accent {
                    *c = target.accent;
                }
            }),
        }
    }
}

fn opacity(shape: &mut Shape, alpha: f32) {
    if alpha >= 1. {
        return;
    }
    match shape {
        // Adjusting all galley vertex colors would copy the glyphs on every frame.
        Shape::Text(text) => text.opacity_factor *= alpha,
        Shape::Vec(group) => group.iter_mut().for_each(|s| opacity(s, alpha)),
        _ => egui::epaint::shape_transform::adjust_colors(shape, move |c| {
            if *c != Color32::PLACEHOLDER {
                *c = c.gamma_multiply(alpha);
            }
        }),
    }
}

#[derive(Clone)]
struct Picture {
    rect: Rect,
    items: Vec<ClippedShape>,
    ready: bool,
}

impl Picture {
    fn at(&self, rect: Rect, alpha: f32) -> Self {
        // The animated aperture may be as flat as a clip. Cover it with the
        // original aspect ratio and crop, preserving round objects and type.
        let scale = (rect.size() / self.rect.size()).max_elem();
        let transform = TSTransform {
            scaling: scale,
            translation: rect.center().to_vec2() - self.rect.center().to_vec2() * scale,
        };
        let mut items = Vec::with_capacity(self.items.len());
        for item in &self.items {
            let clip_rect = transform.mul_rect(item.clip_rect).intersect(rect);
            if !clip_rect.is_positive() {
                continue;
            }
            let mut shape = item.shape.clone();
            if rect != self.rect {
                shape.transform(transform);
            }
            opacity(&mut shape, alpha);
            items.push(ClippedShape { clip_rect, shape });
        }
        Self {
            rect,
            items,
            ready: self.ready,
        }
    }
}

#[derive(Clone)]
struct Pane {
    panel: PanelId,
    rect: Rect,
    fill: Color32,
    items: Vec<ClippedShape>,
    // Index in the pane where the native image sits, below its decorations.
    picture: Option<(usize, Picture)>,
}

impl Pane {
    fn contents(&self, include_picture: bool) -> impl Iterator<Item = &ClippedShape> {
        let (index, image) = self
            .picture
            .as_ref()
            .filter(|_| include_picture)
            .map_or((0, &[][..]), |(i, p)| (*i, p.items.as_slice()));
        self.items[..index]
            .iter()
            .chain(image)
            .chain(&self.items[index..])
    }

    fn append(&mut self, src: &Pane, crop: Rect, alpha: f32, image: bool, ink: (Ink, Ink)) {
        if alpha <= 0. {
            return;
        }
        let delta = self.rect.min - crop.min;
        for item in src.contents(image) {
            let clip_rect = item
                .clip_rect
                .intersect(crop)
                .translate(delta)
                .intersect(self.rect);
            if !clip_rect.is_positive() {
                continue;
            }
            let mut shape = item.shape.clone();
            match &mut shape {
                Shape::Text(t) => t.pos += delta,
                Shape::Rect(r) if r.rect == src.rect => {
                    // The interpolated panel already owns its opaque surface.
                    if r.stroke.is_empty() && r.fill.is_opaque() {
                        continue;
                    }
                    r.rect = self.rect;
                }
                _ if delta != Vec2::ZERO => shape.translate(delta),
                _ => {}
            }
            ink.0.apply(ink.1, &mut shape);
            opacity(&mut shape, alpha);
            self.items.push(ClippedShape { clip_rect, shape });
        }
    }
}

#[derive(Clone, Default)]
struct Scene {
    native: bool,
    panes: Vec<Pane>,
    overlay: Option<Picture>,
    feedback: Vec<ClippedShape>,
    edge: Color32,
    fill: Color32,
    ink: Ink,
}

impl Scene {
    fn capture(list: &PaintList, frames: &[Painted], display: Option<Display>, leo: bool) -> Self {
        let mut scene = Self {
            native: true,
            ink: if leo {
                Ink {
                    icon: leonardo::MUTED,
                    accent: leonardo::RED,
                }
            } else {
                Ink {
                    icon: color::ICON,
                    accent: color::ACCENT,
                }
            },
            edge: if leo { leonardo::EDGE } else { color::APP_BG },
            fill: if leo { leonardo::PANEL } else { color::PANEL },
            ..Default::default()
        };
        for (i, frame) in frames.iter().enumerate() {
            let start = frame.start.0;
            // Keep the dock backing and splitter marks between groups too.
            // At rest and at the first sample, replay the exact native order.
            let end = frames
                .get(i + 1)
                .map_or_else(|| list.next_idx().0, |f| f.start.0);
            let mut items: Vec<_> = list
                .all_entries()
                .skip(start)
                .take(end - start)
                .cloned()
                .collect();
            let picture = display
                .filter(|d| {
                    d.start >= start && d.end <= frame.end.0 && role(&frame.panel) == "viewer"
                })
                .map(|d| {
                    (
                        d.start - start,
                        Picture {
                            rect: d.rect,
                            ready: d.ready,
                            items: items.drain(d.start - start..d.end - start).collect(),
                        },
                    )
                });
            let fill = items
                .iter()
                .rev()
                .find_map(|s| match &s.shape {
                    Shape::Rect(r)
                        if r.fill.is_opaque() && r.rect.contains_rect(frame.rect.shrink(2.)) =>
                    {
                        Some(r.fill)
                    }
                    _ => None,
                })
                .unwrap_or(scene.fill);
            scene.panes.push(Pane {
                panel: frame.panel.clone(),
                rect: frame.rect,
                fill,
                items,
                picture,
            });
        }
        scene
    }

    fn image(&self) -> Option<&Picture> {
        self.overlay.as_ref().or_else(|| {
            self.panes
                .iter()
                .find_map(|p| p.picture.as_ref().map(|(_, image)| image))
        })
    }

    fn emit(&self, full: Rect, mut add: impl FnMut(Rect, Shape)) {
        let base = if self.native { self.edge } else { self.fill };
        add(full, Shape::rect_filled(full, 0., base));
        for pane in &self.panes {
            if !self.native {
                if !pane.rect.intersect(full).is_positive() {
                    continue;
                }
                // Keep each pane opaque as other panes cross underneath.
                let border = pane.rect.expand(crate::theme::metrics::PANEL_GAP * 0.5);
                add(full, Shape::rect_filled(border, 0., self.edge));
                add(full, Shape::rect_filled(pane.rect, 0., pane.fill));
            }
            for s in pane.contents(true) {
                add(s.clip_rect, s.shape.clone());
            }
        }
        self.foreground(add);
    }

    fn foreground(&self, mut add: impl FnMut(Rect, Shape)) {
        for s in self
            .feedback
            .iter()
            .chain(self.overlay.iter().flat_map(|p| &p.items))
        {
            add(s.clip_rect, s.shape.clone());
        }
    }

    fn paint(&self, list: &mut PaintList, full: Rect, mut index: usize) {
        // Reuse the native command slots. Appending a whole second dock would
        // grow the arena and leave thousands of empty entries to tessellate.
        let end = list.next_idx().0;
        self.emit(full, |clip, shape| {
            if index < end {
                list.set(ShapeIdx(index), clip, shape);
            } else {
                list.add(clip, shape);
            }
            index += 1;
        });
        for i in index..end {
            list.reset_shape(ShapeIdx(i));
        }
    }

    fn fade_from(mut self, previous: &Self, full: Rect, alpha: f32) -> Self {
        // Keep the composite as the origin of another reduced-motion switch.
        // No translation or zoom, including for arrivals and cancellations.
        previous.emit(full, |clip_rect, mut shape| {
            opacity(&mut shape, alpha);
            self.feedback.push(ClippedShape { clip_rect, shape });
        });
        self
    }

    fn group(&self, key: &str) -> Vec<&Pane> {
        let mut group: Vec<_> = self
            .panes
            .iter()
            .filter(|p| role(&p.panel) == key)
            .collect();
        let horizontal = across(&group);
        group.sort_by(|a, b| {
            let coord = |p: &Pane| {
                if horizontal {
                    p.rect.center().x
                } else {
                    p.rect.center().y
                }
            };
            coord(a).total_cmp(&coord(b))
        });
        group
    }
}

// Split along the axis separating the resulting panes. A crop is a slice
// of one panel's original content, never a second copy of all its labels.
fn across(panes: &[&Pane]) -> bool {
    let mut centers = Rect::NOTHING;
    for pane in panes {
        centers.extend_with(pane.rect.center());
    }
    centers.width() >= centers.height()
}

fn slice<'a>(
    group: &[&'a Pane],
    i: usize,
    count: usize,
    horizontal: bool,
) -> Option<(&'a Pane, Rect)> {
    if group.is_empty() {
        return None;
    }
    let n = group.len();
    let index = i * n / count;
    let pane = group[index];
    let first = (index * count).div_ceil(n);
    let next = ((index + 1) * count).div_ceil(n);
    let mut rect = pane.rect;
    if next - first > 1 {
        let interval = |k: usize| (k - first) as f32 / (next - first) as f32;
        let a = interval(i);
        let b = interval(i + 1);
        let size = pane.rect.size();
        if horizontal {
            rect.min.x += size.x * a;
            rect.max.x = pane.rect.left() + size.x * b;
        } else {
            rect.min.y += size.y * a;
            rect.max.y = pane.rect.top() + size.y * b;
        }
    }
    Some((pane, rect))
}

struct Motion {
    start: f64,
    from: Scene,
    origin: Option<(Anchor, bool)>,
    // Opening a document can already have its own warm preview on the
    // click pass. Pin that group before lifting it, never swap in flight.
    item: Option<Picture>,
    handoff: Option<f32>,
}

impl Motion {
    fn panels(&self, dest: &Scene, full: Rect, seconds: f32) -> Scene {
        let src = &self.from;
        let t = spring(seconds / ARRIVE);
        let mut out = Scene {
            ink: src.ink.towards(dest.ink, t),
            edge: lerp(src.edge, dest.edge, t),
            fill: lerp(src.fill, dest.fill, t),
            ..Default::default()
        };
        let entering = matches!(self.origin, Some((_, false))) && src.overlay.is_none();
        let returning = matches!(self.origin, Some((_, true)));
        let mut roles = Vec::new();
        for p in dest.panes.iter().chain(&src.panes) {
            let key = role(&p.panel);
            if roles.contains(&key) {
                continue;
            }
            roles.push(key);
            let old = src.group(key);
            let new = dest.group(key);
            let count = old.len().max(new.len());
            let horizontal = across(if old.len() > new.len() { &old } else { &new });
            for i in 0..count {
                let left = slice(&old, i, count, horizontal);
                let right = slice(&new, i, count, horizontal);
                let (p, r) = right.or(left).unwrap();
                let a = left.map_or_else(|| edge(r, full), |(_, r)| r);
                let b = right.map_or_else(|| edge(r, full), |(_, r)| r);
                let progress = if left.is_none() {
                    spring((seconds - 0.04) / (ARRIVE - 0.04))
                } else {
                    t
                };
                let rect = a.lerp_towards(&b, progress);
                if !rect.intersects(full) {
                    continue;
                }
                let mut pane = Pane {
                    panel: p.panel.clone(),
                    rect,
                    fill: lerp(
                        left.map_or(src.fill, |(p, _)| p.fill),
                        right.map_or(dest.fill, |(p, _)| p.fill),
                        t,
                    ),
                    items: Vec::with_capacity(p.items.len()),
                    picture: None,
                };
                let stable = left.zip(right).is_some_and(|((l, _), (r, _))| {
                    l.panel == r.panel
                        && l.rect == r.rect
                        && l.fill == r.fill
                        && key != TOP
                        && key != "viewer"
                });
                if let Some((l, _)) = left
                    && !stable
                {
                    pane.append(
                        l,
                        a,
                        1. - fade((seconds - 0.025) / 0.155),
                        entering || src.overlay.is_some(),
                        (src.ink, out.ink),
                    );
                }
                if let Some((r, _)) = right {
                    let alpha = if stable {
                        1.
                    } else {
                        fade((seconds - 0.045) / 0.145)
                    };
                    pane.append(
                        r,
                        b,
                        alpha,
                        returning || src.image().is_none(),
                        (dest.ink, out.ink),
                    );
                }
                out.panes.push(pane);
            }
        }
        out
    }

    fn picture(&self, dest: &Scene, seconds: f32) -> Option<Picture> {
        let previous = self.from.image()?;
        let mut start = previous.rect;
        let mut end = dest.image().map_or_else(
            || {
                dest.panes
                    .iter()
                    .find(|p| role(&p.panel) == "viewer")
                    .map_or(start, |p| p.rect)
            },
            |p| p.rect,
        );
        let mut delay = 0.;
        let mut alpha = 1.;
        let mut cropped;
        let mut picture = self.item.as_ref().unwrap_or(previous);
        if let Some((anchor, back)) = &self.origin {
            if *back {
                end = anchor.rect;
            } else if self.from.overlay.is_none() {
                start = anchor.rect;
                delay = 0.024;
                alpha = fade(seconds / 0.046);
                if self.item.is_none() && anchor.source == Source::Viewer {
                    cropped = previous.clone();
                    cropped.rect = start.intersect(previous.rect);
                    if cropped.rect.is_positive() {
                        picture = &cropped;
                    }
                }
            }
        }
        let t = spring((seconds - delay) / (ARRIVE - delay));
        let rect = start.lerp_towards(&end, t);
        if let Some(time) = self.handoff {
            if seconds >= time
                && dest.image().is_some_and(|p| {
                    p.ready && p.rect == rect && p.rect == picture.rect && p.items == picture.items
                })
            {
                return None;
            }
            alpha *= 1. - fade((seconds - time) / (DURATION - ARRIVE));
        }
        (alpha > 0.).then(|| picture.at(rect, alpha))
    }

    fn respond(&self, shown: &mut Scene, seconds: f32) {
        let Some((anchor, back)) = &self.origin else {
            return;
        };
        let t = if *back {
            (seconds - 0.27) / 0.11
        } else {
            seconds / 0.095
        };
        if !(0.0..1.).contains(&t) {
            return;
        }
        let pulse = if *back {
            (t * std::f32::consts::PI).sin()
        } else {
            1. - fade(t)
        };
        let delta = vec2(0., -2. * pulse);
        let raised = anchor.rect.translate(delta);
        let scene = if *back { &*shown } else { &self.from };
        let mut feedback = Vec::new();
        // Lift the actual clipped row (including its text), not just an outline.
        for pane in &scene.panes {
            if !pane.rect.intersects(anchor.rect) {
                continue;
            }
            for item in pane.contents(true) {
                let clip_rect = item.clip_rect.intersect(anchor.rect);
                if clip_rect.is_positive()
                    && item.shape.visual_bounding_rect().intersects(clip_rect)
                {
                    let mut shape = item.shape.clone();
                    shape.translate(delta);
                    opacity(&mut shape, pulse);
                    feedback.push(ClippedShape {
                        clip_rect: clip_rect.translate(delta),
                        shape,
                    });
                }
            }
        }
        feedback.push(ClippedShape {
            clip_rect: raised,
            shape: Shape::rect_filled(raised, 2., Color32::from_white_alpha((37. * pulse) as u8)),
        });
        feedback.push(ClippedShape {
            clip_rect: raised,
            shape: Shape::rect_stroke(
                raised,
                2.,
                egui::Stroke::new(1., Color32::from_white_alpha((112. * pulse) as u8)),
                egui::StrokeKind::Inside,
            ),
        });
        shown.feedback = feedback;
    }
}

#[derive(Default)]
pub(super) struct Transition {
    workspace: String,
    previous: String,
    motion: Option<Motion>,
    visible: Scene,
}

impl Transition {
    pub(super) fn previous_workspace(&self) -> Option<&str> {
        self.motion
            .as_ref()?
            .origin
            .is_none()
            .then_some(&self.previous)
    }

    pub(super) fn opening(&self) -> bool {
        matches!(
            self.motion.as_ref().and_then(|m| m.origin.as_ref()),
            Some((_, false))
        )
    }
}

impl Navigator {
    pub(in crate::workbench) fn prepare(
        &self,
        ui: &Ui,
        frames: &mut Vec<Painted>,
        start: ShapeIdx,
        pages: ShapeIdx,
        strips: Rect,
    ) {
        let full = ui.max_rect();
        frames.clear();
        // The first shape is the full-window background. Track both strips
        // independently of the dock; their heights vary by workspace.
        frames.push(Painted {
            panel: TOP.into(),
            rect: full.with_max_y(strips.top()),
            start: ShapeIdx(start.0 + 1),
            end: pages,
        });
        let end = mark(ui);
        if pages != end {
            frames.push(Painted {
                panel: BOTTOM.into(),
                rect: full.with_min_y(strips.bottom() + 1.),
                start: pages,
                end,
            });
        }
        let target = self
            .origin
            .as_ref()
            .or_else(|| self.animation.motion.as_ref()?.origin.as_ref());
        ui.ctx().data_mut(|d| {
            d.remove::<Display>(Id::new("suite.display"));
            d.remove::<Rect>(Id::new("suite.landing"));
            let id = Id::new("suite.return");
            if let Some((a, true)) = target {
                d.insert_temp(id, a.clone());
            } else {
                d.remove::<Anchor>(id);
            }
        });
    }

    pub(in crate::workbench) fn animate(
        &mut self,
        ui: &Ui,
        full: Rect,
        workspace: &str,
        frames: &[Painted],
        reduce: bool,
    ) {
        let now = ui.input(|i| i.time);
        let a = &mut self.animation;
        if a.workspace != workspace || self.origin.is_some() {
            let origin = self
                .origin
                .take()
                .filter(|(anchor, _)| anchor.rect.is_finite() && anchor.rect.is_positive());
            // Use the original texture and UVs on reversal. Repeatedly fitting
            // an already cropped aperture would permanently lose its margins.
            let item = a.motion.as_ref().and_then(|old| {
                a.visible.overlay.as_ref()?;
                let elapsed = (now - old.start) as f32;
                (0.046..ARRIVE)
                    .contains(&elapsed)
                    .then(|| old.item.as_ref().or_else(|| old.from.image()).cloned())?
            });
            a.motion = (!a.visible.panes.is_empty()).then(|| Motion {
                start: now,
                from: std::mem::take(&mut a.visible),
                origin,
                item,
                handoff: None,
            });
            a.previous = std::mem::replace(&mut a.workspace, workspace.into());
        }
        let (display, landing) = ui.ctx().data(|d| {
            (
                d.get_temp::<Display>(Id::new("suite.display")),
                d.get_temp::<Rect>(Id::new("suite.landing")),
            )
        });
        let layer = ui.layer_id();
        let mut repaint = false;
        ui.ctx().graphics_mut(|g| {
            let Some(list) = g.get(layer) else {
                return;
            };
            let mut dest = Scene::capture(list, frames, display, workspace.starts_with("leonardo"));
            // These three Blender controls use their own foreground Areas.
            // Reparent only the paint. Their native hit targets stay live.
            let strips = [
                ("blend.top", TOP),
                ("blend.status", BOTTOM),
                ("blend.timeline", "timeline"),
            ]
            .map(|(id, panel)| {
                (
                    egui::LayerId::new(egui::Order::Foreground, Id::new(id)),
                    panel,
                )
            });
            if workspace == "blender" {
                for (id, panel) in strips {
                    if let Some(area) = g.get(id)
                        && let Some(pane) = dest.panes.iter_mut().find(|p| role(&p.panel) == panel)
                    {
                        pane.items.extend(area.all_entries().cloned());
                    }
                }
            }
            let Some(motion) = &mut a.motion else {
                a.visible = dest;
                return;
            };
            let seconds = (now - motion.start).max(0.) as f32;
            if let Some((anchor, true)) = &mut motion.origin
                && let Some(rect) = landing
            {
                anchor.rect = rect;
            }
            let ready = dest.image().is_none_or(|p| p.ready)
                || motion.from.image().is_none()
                || matches!(motion.origin, Some((_, true)));
            if seconds <= 0.024
                && motion.item.is_none()
                && matches!(motion.origin, Some((_, false)))
                && motion.from.overlay.is_none()
            {
                motion.item = dest.image().filter(|p| p.ready).cloned();
            }
            if ready && motion.handoff.is_none() {
                motion.handoff = Some(if seconds <= ARRIVE { ARRIVE } else { seconds });
            }
            if !ready {
                motion.handoff = None;
            }
            let end = if reduce {
                FADE
            } else {
                motion
                    .handoff
                    .map_or(f32::INFINITY, |time| time + DURATION - ARRIVE)
            };
            if seconds >= end {
                // Leave the actual destination list untouched on the final pass.
                a.motion = None;
                a.visible = dest;
                return;
            }
            let native = seconds > 0. && (reduce || (seconds >= ARRIVE && ready));
            if !native {
                for (id, _) in strips {
                    if let Some(area) = g.get_mut(id) {
                        for i in 0..area.next_idx().0 {
                            area.reset_shape(ShapeIdx(i));
                        }
                    }
                }
            }
            let list = g.entry(layer);
            // Once at rest, publication by the native viewer wakes the UI.
            repaint = seconds < DURATION || ready;
            let mut shown = if seconds == 0. {
                // In particular, keep the current overlay and the ordering of
                // handles on a reversal. Do not slice the starting frame twice.
                motion.from.clone()
            } else if reduce {
                dest.fade_from(&motion.from, full, 1. - fade(seconds / FADE))
            } else {
                let overlay = motion.picture(&dest, seconds);
                let mut frame = if native {
                    dest
                } else {
                    motion.panels(&dest, full, seconds)
                };
                frame.overlay = overlay;
                frame
            };
            if !reduce {
                motion.respond(&mut shown, seconds);
            }
            if native {
                // After arrival, leave the native drawing and its antialiasing
                // completely alone. Only the fading cover remains.
                shown.foreground(|clip, shape| {
                    list.add(clip, shape);
                });
            } else {
                shown.paint(list, full, frames[0].start.0 - 1);
            }
            a.visible = shown;
        });
        if repaint {
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{TextureId, pos2};

    fn image(rect: Rect, texture: u64) -> Picture {
        Picture {
            rect,
            ready: true,
            items: vec![ClippedShape {
                clip_rect: rect,
                shape: Shape::image(
                    TextureId::User(texture),
                    rect,
                    Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                    Color32::WHITE,
                ),
            }],
        }
    }

    fn fixture(rect: Rect, id: u64) -> Scene {
        Scene {
            overlay: Some(image(rect, id)),
            ..Default::default()
        }
    }

    fn motion(from: Scene) -> Motion {
        Motion {
            from,
            start: 0.,
            origin: None,
            item: None,
            handoff: Some(ARRIVE),
        }
    }

    #[test]
    fn one_texture_moves_monotonically_and_reverses_at_the_visible_frame() {
        let start = Rect::from_min_size(pos2(581., 751.), vec2(734., 17.));
        let end = Rect::from_min_size(pos2(142., 62.), vec2(1072., 603.));
        let flight = motion(fixture(start, 11));
        let destination = fixture(end, 22);
        let mut last = start;
        for i in 0..=75 {
            let frame = flight.picture(&destination, i as f32 / 240.).unwrap();
            let r = frame.rect;
            let v = r.center() - last.center();
            assert!(v.x <= 0.001 && v.y <= 0.001 && v.length() < 24.);
            assert!(r.width() >= last.width() - 0.001 && r.height() >= last.height() - 0.001);
            assert_eq!(frame.items.len(), 1);
            assert_eq!(frame.items[0].shape.texture_id(), TextureId::User(11));
            if i == 17 {
                let reverse = motion(Scene {
                    overlay: Some(frame),
                    ..Default::default()
                });
                let shown = reverse.picture(&flight.from, 0.).unwrap();
                assert_eq!(shown.rect, r);
                assert_eq!(shown.items[0].shape.texture_id(), TextureId::User(11));
            }
            last = r;
        }
        assert_eq!(last, end);
        assert!(flight.picture(&destination, DURATION).is_none());
    }

    #[test]
    fn replay_preserves_earlier_ui_and_clears_surplus_native_commands() {
        let r = Rect::from_min_size(pos2(0., 0.), vec2(400., 300.));
        let scene = fixture(r, 18);
        let mut list = PaintList::default();
        let marker = Shape::rect_filled(r, 0., Color32::BLUE);
        for _ in 0..5 {
            list.add(r, marker.clone());
        }
        scene.paint(&mut list, r, 1);
        let entries: Vec<_> = list.all_entries().collect();
        assert_eq!(entries.len(), 5);
        assert_eq!(entries[0].shape, marker);
        assert_eq!(entries[2].shape.texture_id(), TextureId::User(18));
        assert_eq!(entries[3].shape, Shape::Noop);
        assert_eq!(entries[4].shape, Shape::Noop);
    }

    #[test]
    fn slow_destination_only_takes_over_after_publication() {
        let start = Rect::from_min_size(pos2(40., 82.), vec2(640., 360.));
        let end = Rect::from_min_size(pos2(96., 77.), vec2(800., 450.));
        let mut flight = motion(fixture(start, 5));
        let mut dest = fixture(end, 9);
        dest.overlay.as_mut().unwrap().ready = false;
        flight.handoff = None;
        let held = flight.picture(&dest, 1.).unwrap();
        assert_eq!(held.rect, end);
        assert_eq!(held.items[0].shape.texture_id(), TextureId::User(5));
        dest.overlay.as_mut().unwrap().ready = true;
        flight.handoff = Some(1.);
        assert_eq!(flight.picture(&dest, 1.).unwrap().items, held.items);
        assert!(flight.picture(&dest, 1.08).is_none());
    }

    #[test]
    fn reduced_motion_carries_the_visible_mix_across_an_interruption() {
        let r = Rect::from_min_size(pos2(0., 0.), vec2(400., 300.));
        let start = fixture(r, 12);
        let mid = Scene::default().fade_from(&start, r, 0.5);
        let again = Scene::default().fade_from(&mid, r, 0.5);
        let last = again.feedback.last().unwrap();
        assert_eq!(last.shape.texture_id(), TextureId::User(12));
        assert_eq!(last.shape.visual_bounding_rect(), r);
        let Shape::Mesh(mesh) = &last.shape else {
            unreachable!()
        };
        assert_eq!(mesh.vertices[0].color.a(), 64);
    }

    #[test]
    fn tile_edges_remain_coincident_at_fractional_scale() {
        let mut src = image(Rect::from_min_size(pos2(11., 23.), vec2(512., 512.)), 1);
        let other = image(src.rect.translate(vec2(512., 0.)), 2);
        src.rect |= other.rect;
        src.items.extend(other.items);
        let dest = Rect::from_min_size(pos2(14.5, 72.25), vec2(371.5, 101.75));
        let result = src.at(dest, 1.);
        let (a, b) = (&result.items[0], &result.items[1]);
        assert_eq!(a.clip_rect.right(), b.clip_rect.left());
        assert_eq!(
            a.shape.visual_bounding_rect().right(),
            b.shape.visual_bounding_rect().left()
        );
        assert_eq!(a.clip_rect.union(b.clip_rect), dest);
    }

    #[test]
    fn role_groups_split_the_source_and_merge_back_without_repeating_it() {
        let rect = Rect::from_min_size(pos2(0., 0.), vec2(1400., 600.));
        let pane = Pane {
            panel: "composition:main".into(),
            rect,
            fill: color::PANEL,
            items: vec![],
            picture: None,
        };
        let pair = [&pane];
        let (_, a) = slice(&pair, 0, 2, true).unwrap();
        let (_, b) = slice(&pair, 1, 2, true).unwrap();
        assert_eq!(a.union(b), rect);
        assert_eq!(a.right(), b.left());
        for group in [
            ["composition:main", "edit_source", "edit_program"],
            ["project", "grade.pool", "blend.objects"],
            ["timeline", "edit_timeline", "grade.clips"],
            ["properties", "edit_effect_controls", "ps.properties"],
            ["ai.tools", "edit_tools", "ps.tools"],
        ] {
            let [a, b, c] = group.map(PanelId::new);
            assert_eq!(role(&a), role(&b));
            assert_eq!(role(&a), role(&c));
        }
    }

    #[test]
    fn return_uses_only_the_requested_item_and_site_after_scroll() {
        let ctx = Context::default();
        let path = PrimPath::new("/comp/layers/shape").unwrap();
        let rect = Rect::from_min_size(pos2(7., 20.), vec2(42., 18.));
        ctx.data_mut(|d| {
            d.insert_temp(
                Id::new("suite.return"),
                Anchor {
                    path: path.clone(),
                    rect,
                    source: Source::Name,
                },
            )
        });
        Source::Bar.locate(&ctx, &path, rect);
        Source::Name.locate(&ctx, &PrimPath::new("/comp/layers/other").unwrap(), rect);
        let key = Id::new("suite.landing");
        assert!(ctx.data(|d| d.get_temp::<Rect>(key)).is_none());
        let now = rect.translate(vec2(0., -13.));
        Source::Name.locate(&ctx, &path, now);
        assert_eq!(ctx.data(|d| d.get_temp::<Rect>(key)), Some(now));
    }
}
