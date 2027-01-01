//! Presentation only. Work on the already emitted timeline primitives, after
//! layout and hit testing. Keep just screen coordinates for visible rows.
//! The unshared timeline never enters this pass.
use super::*;
use bae_model::{Change, EventOrigin};
use bae_ui::pointers::{PointerAt, Pointers};
use bae_ui::presence::Collaborator;
use egui::layers::ShapeIdx;

const SLIDE: f64 = 0.18;
const END: f64 = 0.30;
const LIMIT: usize = 200;

// A headless panel test has no desktop user. Its preference comes from
// the egui style (zero animation time) instead of the host's login session.
fn reduced_motion() -> bool {
    !cfg!(test) && bae_platform::system::reduced_motion()
}

#[derive(Default)]
pub(super) struct Motion {
    view: Option<(PrimPath, Rect, Time, Time, f32, f32)>,
    revision: u64,
    bars: HashMap<PrimPath, Rect>,
    keys: HashMap<(PrimPath, String), Vec<f32>>,
    active: HashMap<PrimPath, Move>,
    fade: Option<f64>,
}

struct Move {
    start: Option<f64>,
    tint: Color32,
    from: Option<Rect>,
    removed: bool,
    keys: HashMap<(PrimPath, String), Vec<f32>>,
}

impl Move {
    fn phase(&self, now: f64) -> (f32, f32) {
        let Some(start) = self.start else {
            return (0., 0.);
        };
        let age = now - start;
        let t = (age / SLIDE).clamp(0., 1.) as f32;
        let tint = ((END - age) / (END - SLIDE)).clamp(0., 1.) as f32;
        (t * t * (3. - 2. * t), 0.35 * tint)
    }
}

fn folded(rect: Rect, y: f32) -> Rect {
    Rect::from_min_max(pos2(rect.left(), y), pos2(rect.right(), y))
}

// The prim may be an effect, mask or shape inside the layer. No stage lookup.
fn layer<'a>(path: &'a PrimPath, prefix: &str) -> Option<&'a str> {
    let path = path.as_str();
    let rest = path.strip_prefix(prefix)?;
    let name = rest.split('/').next()?;
    (!name.is_empty()).then(|| &path[..prefix.len() + name.len()])
}

impl Motion {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint(
        &mut self,
        ui: &Ui,
        cx: &PanelContext<'_>,
        comp: &PrimPath,
        people: &[Collaborator],
        body: Rect,
        axis: &TimeAxis,
        offset: f32,
        bars: &[(Rect, PrimPath)],
        props: &[(Rect, PrimPath, String)],
        busy: &[PrimPath],
        skip: bool,
    ) {
        let stage = cx.stage;
        let view = (comp.clone(), body, axis.start, axis.span, axis.left, offset);
        let now = ui.input(|i| i.time);
        if skip
            || ui.style().animation_time <= 0.
            || bae_gpu::level::level() == bae_gpu::level::Level::Low
        {
            *self = Self::default();
            return;
        }
        let reset = self.view.as_ref() != Some(&view);
        if reset {
            *self = Self {
                view: Some(view),
                revision: stage.revision(),
                ..Self::default()
            };
            let _ = stage.changes_since(self.revision);
        } else if self.revision != stage.revision() {
            self.receive(cx, comp, people, bars, props, now, busy);
            self.revision = stage.revision();
        } else if self.active.is_empty()
            && self.fade.is_none()
            && busy.is_empty()
            && self.keys.len() == props.len()
            && props
                .iter()
                .all(|(_, p, a)| self.keys.contains_key(&(p.clone(), a.clone())))
            && self.bars.len() == bars.len()
            && bars.iter().all(|(r, l)| self.bars.get(l) == Some(r))
        {
            return;
        }

        let graph = body.with_min_x(axis.left);
        let painter = ui.painter().with_clip_rect(graph);
        self.active.retain(|layer, m| {
            if busy.iter().any(|target| layer.is_prefix_of(target)) {
                if m.start.take().is_some() {
                    m.from = self.bars.get(layer).copied();
                    for (id, xs) in &mut m.keys {
                        if let Some(current) = self.keys.get(id) {
                            xs.clone_from(current);
                        }
                    }
                }
            } else {
                m.start.get_or_insert(now);
            }
            m.start.is_none_or(|t| now - t < END)
        });
        let mut edits = Vec::new();
        self.bars.clear();
        for (rect, path) in bars {
            let mut shown = *rect;
            if let Some(m) = self.active.get(path) {
                let (t, amount) = m.phase(now);
                if let Some(from) = m.from {
                    shown = from.lerp_towards(rect, t);
                }
                edits.push((*rect, shown, m.tint, amount));
            }
            self.bars.insert(path.clone(), shown);
        }
        for m in self.active.values().filter(|m| m.removed) {
            if let Some(from) = m.from {
                let (t, amount) = m.phase(now);
                let rect = from.lerp_towards(&folded(from, from.center().y), t);
                painter.rect_filled(rect, 0., m.tint.gamma_multiply(amount * 2.));
            }
        }
        self.keys.clear();
        if !edits.is_empty() || !props.is_empty() {
            self.reposition(ui, graph, &edits, props, now);
        }
        if let Some(start) = self.fade {
            let left = 1. - ((now - start) / SLIDE) as f32;
            if left > 0. {
                ui.painter()
                    .rect_filled(body, 0., color::PANEL.gamma_multiply(0.5 * left));
            } else {
                self.fade = None;
            }
        }
        if self.fade.is_some() || self.active.values().any(|m| m.start.is_some()) {
            ui.ctx().request_repaint();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn receive(
        &mut self,
        cx: &PanelContext<'_>,
        comp: &PrimPath,
        people: &[Collaborator],
        bars: &[(Rect, PrimPath)],
        props: &[(Rect, PrimPath, String)],
        now: f64,
        busy: &[PrimPath],
    ) {
        let Some(events) = cx.stage.changes_since(self.revision) else {
            self.active.clear();
            return;
        };
        let prefix = format!("{comp}/layers/");
        let mut touched = HashMap::new();
        let mut local = HashSet::new();
        for event in events {
            let remote = event.origin == EventOrigin::Remote
                && event
                    .author
                    .as_ref()
                    .is_none_or(|id| id.is_user() && id != cx.author)
                && !event.sublayers.iter().any(|s| s.is_agent_proposal());
            for change in &event.changes {
                let Some(path) = layer(change.path(), &prefix) else {
                    continue;
                };
                if !remote {
                    local.insert(path);
                    continue;
                }
                let flags = touched
                    .entry(path)
                    .or_insert((false, false, event.author.as_ref()));
                flags.0 |=
                    matches!(change, Change::PrimCreated { .. }) && path == change.path().as_str();
                flags.1 |=
                    matches!(change, Change::PrimRemoved { .. }) && path == change.path().as_str();
                if flags.2 != event.author.as_ref() {
                    flags.2 = None;
                }
                if touched.len() > LIMIT {
                    self.active.clear();
                    self.fade = (busy.is_empty() && !reduced_motion()).then_some(now);
                    return;
                }
            }
        }
        self.active.retain(|path, _| !local.contains(path.as_str()));
        if touched.is_empty() {
            return;
        }
        if reduced_motion() {
            self.active.clear();
            self.fade = None;
            return;
        }
        for (name, (created, removed, author)) in touched {
            if local.contains(name) {
                continue;
            }
            let Ok(path) = PrimPath::new(name) else {
                continue;
            };
            let before = self.bars.get(&path).copied();
            let after = bars.iter().find(|(_, p)| p == &path).map(|(r, _)| *r);
            if before.is_none()
                && after.is_none()
                && !props.iter().any(|(_, p, _)| path.is_prefix_of(p))
            {
                continue;
            }
            // Never infer authorship from who happens to be connected. A
            // mixed or anonymous import gets the neutral accent.
            let peer = author.and_then(|id| people.iter().find(|p| p.author.as_ref() == Some(id)));
            let tint = peer.map_or(color::ACCENT, |p| p.color);
            let from = if created && before.is_none() {
                let anchor = peer.and_then(|peer| {
                    let pointers = cx.resources.get::<Pointers>()?;
                    pointers
                        .of_source("collaborators")
                        .into_iter()
                        .find_map(|p| {
                            if p.id == peer.id
                                && let PointerAt::Timeline {
                                    comp: at,
                                    layer: Some(l),
                                    ..
                                } = p.at
                                && at == *comp
                            {
                                self.bars.get(&l).map(|r| r.center().y)
                            } else {
                                None
                            }
                        })
                });
                after.map(|r| folded(r, anchor.unwrap_or(r.center().y)))
            } else {
                before
            };
            let keys = self
                .keys
                .iter()
                .filter(|((p, _), _)| path.is_prefix_of(p))
                .map(|(id, xs)| (id.clone(), xs.clone()))
                .collect();
            self.active.insert(
                path,
                Move {
                    start: None,
                    tint,
                    from,
                    removed: removed && after.is_none(),
                    keys,
                },
            );
        }
    }

    // Apply the same offset to the fill and both edges of a bar, and to
    // both halves of a key. Never change the row, key or bar hit rectangles.
    fn reposition(
        &mut self,
        ui: &Ui,
        graph: Rect,
        bars: &[(Rect, Rect, Color32, f32)],
        props: &[(Rect, PrimPath, String)],
        now: f64,
    ) {
        let id = ui.layer_id();
        let mut tracks = Vec::new();
        for (rect, path, attr) in props {
            if attr.is_empty() {
                continue;
            }
            let key = (path.clone(), attr.clone());
            let movement = self
                .active
                .iter()
                .find(|(p, _)| p.is_prefix_of(path))
                .and_then(|(_, m)| Some((m.keys.get(&key)?, m.phase(now), m.tint)));
            tracks.push((rect.center().y, key, movement, Vec::<f32>::new()));
        }
        ui.ctx().graphics_mut(|g| {
            let list = g.entry(id);
            for i in 0..list.next_idx().0 {
                list.mutate_shape(ShapeIdx(i), |s| {
                    if !s.clip_rect.intersects(graph) {
                        return;
                    }
                    match &mut s.shape {
                        Shape::Rect(r) => {
                            if let Some((_, to, color, amount)) =
                                bars.iter().find(|(from, ..)| r.rect == *from)
                            {
                                r.rect = *to;
                                r.fill = theme::lerp(r.fill, *color, *amount);
                                s.clip_rect = graph;
                            }
                            return;
                        }
                        Shape::LineSegment { points, .. } => {
                            if let Some((from, to, ..)) = bars.iter().find(|(from, ..)| {
                                points[0].x == from.left()
                                    && points[1].x == from.right()
                                    && points[0].y == points[1].y
                                    && from.y_range().contains(points[0].y)
                            }) {
                                let y = if points[0].y < from.center().y {
                                    to.top() + 0.5
                                } else {
                                    to.bottom() - 0.5
                                };
                                *points = [pos2(to.left(), y), pos2(to.right(), y)];
                                s.clip_rect = graph.intersect(*to);
                            }
                            return;
                        }
                        _ => {}
                    }
                    // See keys::paint_key: two filled/outlined halves, a
                    // roving dot, or an index. Coalesce halves by center.
                    let c = match &s.shape {
                        Shape::Path(p) if p.points.len() >= 3 => p.points[0] + vec2(0., 6.5),
                        Shape::Circle(c) if c.radius == 2.5 => c.center,
                        Shape::Text(t) if t.galley.text().parse::<usize>().is_ok() => {
                            t.pos + t.galley.size() * 0.5
                        }
                        _ => return,
                    };
                    if c.x < graph.left() - 7. || c.x > graph.right() + 7. {
                        return;
                    }
                    let Some((_, _, movement, xs)) =
                        tracks.iter_mut().find(|(y, ..)| (*y - c.y).abs() < 0.6)
                    else {
                        return;
                    };
                    if xs.last().is_none_or(|x| (c.x - *x).abs() > 0.01) {
                        xs.push(c.x);
                    }
                    let Some((old, (t, amount), color)) = movement else {
                        return;
                    };
                    let Some(x) = old.get(xs.len() - 1) else {
                        return;
                    };
                    let dx = (*x - c.x) * (1. - *t);
                    match &mut s.shape {
                        Shape::Path(p) => {
                            for point in &mut p.points {
                                point.x += dx;
                            }
                            if p.fill != Color32::TRANSPARENT {
                                p.fill = theme::lerp(p.fill, *color, *amount);
                            }
                        }
                        Shape::Circle(dot) => {
                            dot.center.x += dx;
                            dot.fill = theme::lerp(dot.fill, *color, *amount);
                        }
                        Shape::Text(text) => text.pos.x += dx,
                        _ => {}
                    }
                });
            }
        });
        for (_, key, movement, mut xs) in tracks {
            if let Some((old, (t, _), _)) = movement {
                for (x, from) in xs.iter_mut().zip(old) {
                    *x += (from - *x) * (1. - t);
                }
            }
            self.keys.insert(key, xs);
        }
    }
}
