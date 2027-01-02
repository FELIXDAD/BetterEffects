//! Keyframes in the layer-bar time graph: glyphs, selection, Cmd/Ctrl-click
//! interpolation toggles and drags. A drag moves the selected keyframes by whole
//! frames; Shift snaps the grabbed one to the CTI, other keyframes, markers, In /
//! Out points, the work area and the comp's ends (AE-ANI-070); Alt-dragging the first or last
//! selected keyframe scales the selection's timing about the other end (AE-ANI-071).

use std::collections::HashSet;

use bae_model::AttrSpec;
use bae_motion::KeyEdit;
use bae_ui::skin::{Key, SkinStyle};

use super::*;

/// Snapping distance (points).
const SNAP_PX: f32 = 8.0;
/// Snap indicator.
pub(super) const SNAP: Color32 = Color32::from_rgb(0xff, 0x8c, 0x00);

type Glyph = fn(&egui::Painter, Pos2, &Keyframe, f32, Color32, Stroke);

#[derive(Clone, Copy)]
struct Mark {
    custom: bool,
    paint: Glyph,
    radius: f32,
    roving: f32,
    hit: egui::Vec2,
    clip: f32,
}

impl Mark {
    const CLASSIC: Self = Self {
        custom: false,
        paint: split,
        radius: 6.5,
        roving: 2.5,
        hit: vec2(11., 13.),
        clip: 7.5,
    };
}

thread_local! {
    static MARK: std::cell::Cell<Mark> = const { std::cell::Cell::new(Mark::CLASSIC) };
}

pub(super) fn bind(style: SkinStyle) {
    let size = style.timeline.key_size;
    let radius = size * 0.5;
    let paint: Glyph = match style.timeline.key {
        Key::Classic if size == 13. => return MARK.set(Mark::CLASSIC),
        Key::Classic | Key::Split => split,
        Key::Diamond => diamond,
        Key::Dot => dot,
    };
    MARK.set(Mark {
        custom: true,
        paint,
        radius,
        roving: radius * (2.5 / 6.5),
        // Small glyphs retain the stock minimum pointer target.
        hit: if style.timeline.key == Key::Split && size == 13. {
            Mark::CLASSIC.hit
        } else {
            Mark::CLASSIC.hit.max(egui::Vec2::splat(size))
        },
        clip: radius.max(6.),
    });
}

pub(super) fn hit_size() -> egui::Vec2 {
    MARK.get().hit
}

#[cfg(test)]
pub(super) fn paint_key(p: &egui::Painter, c: Pos2, k: &Keyframe, selected: bool) {
    paint_key_with_ink(p, c, k, key_ink(selected));
}

fn key_ink(selected: bool) -> Color32 {
    if selected {
        color::ACCENT
    } else {
        color::KEYFRAME
    }
}

/// AE keyframe glyph: each half shows its side's interpolation.
fn paint_key_with_ink(p: &egui::Painter, c: Pos2, k: &Keyframe, fill: Color32) {
    let mark = MARK.get();
    let stroke = Stroke::new(1.0, Color32::from_gray(20));
    // Roving keyframes: a small dot (AE).
    if k.flags.roving {
        p.circle(c, mark.roving, fill, stroke);
        return;
    }
    (mark.paint)(p, c, k, mark.radius, fill, stroke);
}

// Only replace linear keys. The two sides of a mixed key must remain legible.
fn dot(p: &egui::Painter, c: Pos2, k: &Keyframe, r: f32, fill: Color32, stroke: Stroke) {
    if k.interp_in == Interpolation::Linear && k.interp_out == Interpolation::Linear {
        p.circle(c, r, fill, stroke);
    } else {
        split(p, c, k, r, fill, stroke);
    }
}

fn diamond(p: &egui::Painter, c: Pos2, k: &Keyframe, r: f32, fill: Color32, stroke: Stroke) {
    if k.interp_in == Interpolation::Linear && k.interp_out == Interpolation::Linear {
        let x = vec2(r, 0.);
        let y = vec2(0., r);
        p.add(Shape::convex_polygon(
            vec![c - y, c + x, c + y, c - x],
            fill,
            stroke,
        ));
    } else {
        split(p, c, k, r, fill, stroke);
    }
}

/// Each half shows its side's interpolation.
fn split(p: &egui::Painter, c: Pos2, k: &Keyframe, r: f32, fill: Color32, stroke: Stroke) {
    let half = |left: bool, interp: Interpolation, auto: bool| -> Vec<Pos2> {
        let s = if left { -1.0 } else { 1.0 };
        match interp {
            Interpolation::Hold => vec![
                c + vec2(0.0, -r),
                c + vec2(s * r * 0.8, -r),
                c + vec2(s * r * 0.8, r),
                c + vec2(0.0, r),
            ],
            Interpolation::Bezier if auto => (0..=8)
                .map(|i| {
                    let a = std::f32::consts::PI * (i as f32 / 8.0) - std::f32::consts::FRAC_PI_2;
                    c + vec2(s * a.cos() * r, a.sin() * r)
                })
                .collect(),
            Interpolation::Bezier => vec![
                c + vec2(0.0, -r),
                c + vec2(s * r * 0.75, -r),
                c + vec2(s * r * 0.2, 0.0),
                c + vec2(s * r * 0.75, r),
                c + vec2(0.0, r),
            ],
            Interpolation::Linear => {
                vec![c + vec2(0.0, -r), c + vec2(s * r, 0.0), c + vec2(0.0, r)]
            }
        }
    };
    let auto = k.flags.temporal_auto_bezier;
    for (left, interp) in [(true, k.interp_in), (false, k.interp_out)] {
        let pts = half(left, interp, auto);
        p.add(Shape::convex_polygon(pts.clone(), fill, Stroke::NONE));
        p.add(Shape::line(pts, stroke));
    }
}

/// Cmd/Ctrl-click on a keyframe (AE-ANI-049): Linear → Auto Bezier, any Bezier →
/// Linear; with Alt (`hold`): Hold ⇄ Linear. The clicked keyframe `k` decides; when
/// it is selected, every selected keyframe gets the same interpolation (R1 on AE
/// 26), else only the clicked one (`keys`).
pub(crate) fn click_conversion(k: &Keyframe, keys: &[KeyRef], hold: bool) -> Vec<KeyEdit> {
    let both = |i: Interpolation| k.interp_in == i && k.interp_out == i;
    let to = if hold {
        if both(Interpolation::Hold) {
            Some(Interpolation::Linear)
        } else {
            Some(Interpolation::Hold)
        }
    } else if both(Interpolation::Linear) {
        None
    } else {
        Some(Interpolation::Linear)
    };
    keys.iter()
        .map(|key| {
            let mut e = KeyEdit::new(key.clone());
            match to {
                None => e.auto_bezier = Some(true),
                Some(i) => {
                    e.interp_in = Some(i);
                    e.interp_out = Some(i);
                    e.auto_bezier = Some(false);
                    e.continuous = Some(false);
                }
            }
            e
        })
        .collect()
}

/// The keyframes a click on `clicked` acts on: the selection when it holds the
/// clicked keyframe, else the clicked keyframe alone.
pub(crate) fn clicked_set(selected: &[KeyRef], clicked: &KeyRef) -> Vec<KeyRef> {
    if selected.contains(clicked) {
        selected.to_vec()
    } else {
        vec![clicked.clone()]
    }
}

/// Group once at mouse-down. Keep both selection order (for the command)
/// and first occurrence order of properties (for the preview).
#[derive(Debug)]
pub(super) struct KeySelection {
    all: Vec<KeyRef>,
    groups: Vec<Vec<usize>>,
}

impl KeySelection {
    fn new(all: Vec<KeyRef>) -> Self {
        let mut indices = HashMap::new();
        let mut groups = Vec::new();
        for (i, key) in all.iter().enumerate() {
            let group = indices
                .entry((&key.path, key.attr.as_str()))
                .or_insert_with(|| {
                    groups.push(Vec::new());
                    groups.len() - 1
                });
            groups[*group].push(i);
        }
        Self { all, groups }
    }
}

/// Where the dragged keyframes are this frame (computed before the rows draw, so
/// the preview and the release use the same numbers).
#[derive(Clone, Debug)]
pub(super) struct KeyPlan {
    keys: Arc<KeySelection>,
    /// Comp-time offset to the frame boundary or snap target under the grabbed key.
    pub(super) delta: Time,
    /// Alt-drag: every keyframe goes to `anchor + (t - anchor) * factor` (comp time).
    pub(super) scale: Option<(Time, f64)>,
    /// x of the snap target (indicator line).
    pub(super) snap_x: Option<f32>,
}

impl KeyPlan {
    /// New comp time of a dragged keyframe now at comp time `ct`.
    pub(super) fn map(&self, ct: Time) -> Time {
        match self.scale {
            Some((a, f)) => a + Time(((ct - a).0 as f64 * f).round() as i64),
            None => ct + self.delta,
        }
    }

    /// Keyframe time (layer time) of a dragged keyframe after the drag.
    fn key_time(&self, stage: &Stage, k: &KeyRef) -> Time {
        let ct = query::to_comp_time(stage, &k.path, k.time);
        query::to_key_time(stage, &k.path, self.map(ct))
    }

    /// The dragged properties as the release will leave them, for the live
    /// preview (#593).
    pub(super) fn preview(&self, stage: &Stage) -> Vec<bae_anim::AttrOverride> {
        let mut out: Vec<bae_anim::AttrOverride> = Vec::new();
        for group in &self.keys.groups {
            let first = &self.keys.all[group[0]];
            let (path, attr) = (&first.path, first.attr.as_str());
            let Some(spec) = query::attr_spec(stage, path, attr) else {
                continue;
            };
            let timing = query::key_timing(stage, path);
            let edits: Vec<KeyEdit> = group
                .iter()
                .filter_map(|&i| {
                    let k = &self.keys.all[i];
                    let nt = timing.layer_time(self.map(timing.comp_time(k.time)));
                    (nt != k.time).then(|| {
                        let mut e = KeyEdit::new(k.clone());
                        e.time = Some(nt);
                        e
                    })
                })
                .collect();
            if edits.is_empty() {
                continue;
            }
            let mine: Vec<&KeyEdit> = edits.iter().collect();
            out.push(bae_anim::AttrOverride {
                prim: path.clone(),
                attr: attr.to_owned(),
                spec: bae_motion::apply_key_edits(attr, spec, &mine).0,
            });
        }
        out
    }
}

/// What the shown `rows` snap to: the layers' In and Out points and markers, and the
/// keyframes whose properties are open, but those of `except`.
pub(super) fn shown_times(
    stage: &Stage,
    rows: &[Row],
    paths: &[PrimPath],
    except: &HashSet<&KeyRef>,
) -> Vec<Time> {
    let mut out = Vec::new();
    for row in rows {
        if matches!(row.kind, RowKind::Layer)
            && let Some(layer) = paths.get(row.layer_index)
        {
            let t = query::layer_timing(stage, layer);
            out.extend([t.in_point, t.out_point]);
            let markers = bae_motion::markers::markers_of(stage, layer);
            out.extend(
                markers
                    .iter()
                    .map(|(m, t)| query::to_comp_time(stage, m, *t)),
            );
        }
        if let RowKind::Prop { path, attr, .. } = &row.kind
            && let Some(spec) = query::attr_spec(stage, path, attr)
        {
            for t in spec.keyframes.keys() {
                if !except.contains(&KeyRef::new(path.clone(), attr.as_str(), *t)) {
                    out.push(query::to_comp_time(stage, path, *t));
                }
            }
        }
    }
    out
}

/// More keyframes than this in a row (sound turned into keyframes has one for
/// every frame), and only those near the pointer answer to it: a widget each
/// costs more than all the rest of the panel.
const MANY_KEYS: usize = 500;

/// Whether a mark at `x` shows, with others drawn at `last`: closer than a point
/// to one that looks the same it only makes the panel slow.
pub(super) fn apart(last: &mut Option<f32>, x: f32) -> bool {
    let apart = last.is_none_or(|last| (x - last).abs() >= 1.0);
    if apart {
        *last = Some(x);
    }
    apart
}

/// AE 26.2.1: Shift toggles the key alone. The layer and property
/// stay selected even when the last key is turned off, as in a marquee.
fn select_key(s: &mut Session, layer: &PrimPath, key: KeyRef, shift: bool) {
    if !shift {
        s.deselect_all();
    } else if let Some(i) = s.selected_keys.iter().position(|k| k == &key) {
        s.selected_keys.remove(i);
        return;
    }
    if !s.selected_layers.contains(layer) {
        s.selected_layers.push(layer.clone());
    }
    if !s
        .selected_props
        .iter()
        .any(|(p, a)| *p == key.path && *a == key.attr)
    {
        s.selected_props.push((key.path.clone(), key.attr.clone()));
    }
    s.selected_keys.push(key);
}

impl TimelinePanel {
    /// The keyframes of one property row in layer-bar mode.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn key_track(
        &mut self,
        ui: &Ui,
        cx: &mut PanelContext<'_>,
        session: &SharedSession,
        info: &CompInfo,
        axis: &TimeAxis,
        rect: Rect,
        layer: &PrimPath,
        locked: bool,
        timing: bae_anim::LayerTiming,
        path: &PrimPath,
        attr: &str,
        spec: &AttrSpec,
        prop_name: &str,
        key_rects: &mut Vec<(Rect, KeyRef)>,
    ) {
        let stage = cx.stage;
        let cy = rect.center().y;
        let graph = Rect::from_min_max(pos2(axis.left, rect.top()), rect.max);
        let p = ui.painter().with_clip_rect(graph);
        // The times of this property's keyframes among `keys`.
        let own = |keys: &[KeyRef]| -> HashSet<Time> {
            let own = keys.iter().filter(|k| k.path == *path && k.attr == attr);
            own.map(|k| k.time).collect()
        };
        let selected_times = own(&session.lock().selected_keys);
        let moving = self.key_plan.as_ref().map(|p| own(&p.keys.all));
        let many = spec.keyframes.len() > MANY_KEYS;
        // A box selects all it covers, seen or not.
        let boxed = matches!(self.drag, Some(Drag::Marquee { .. }));
        let collect = boxed || self.actor_keys;
        let pointer = ui.input(|i| i.pointer.latest_pos());
        let near = |c: Pos2| pointer.is_some_and(|p| (p - c).abs().max_elem() < 24.0);
        let menus = many && egui::Popup::is_any_open(ui.ctx());
        // Where the last one was drawn, not selected and selected.
        let mut drawn = [None; 2];
        let mut shown: Vec<(KeyRef, &Keyframe, Time, Pos2)> = Vec::new();
        let audio = self
            .bar_audio
            .as_ref()
            .filter(|a| a.layer == *path && attr == common::LEVELS);
        let placement = match audio {
            Some(a) if a.slip => [&timing, &a.timing],
            Some(a) => [&a.timing; 2],
            None => [&timing; 2],
        };
        let mark = MARK.get();
        let visible = graph.expand(mark.clip);
        let mut marks = glyphs::Marks::default();
        let mut previous = None;
        let mut keys = spec.keyframes.iter().enumerate().peekable();
        while let Some((index, (t, k))) = keys.next() {
            let prev = previous.replace(k);
            let selected = selected_times.contains(t);
            let mut ct = placement[usize::from(selected)].comp_time(*t);
            if let (Some(plan), Some(moving)) = (&self.key_plan, &moving)
                && moving.contains(t)
            {
                ct = plan.map(ct);
            }
            let c = pos2(axis.x(ct), cy);
            if !visible.contains(c) {
                continue;
            }
            let shows = !many || apart(&mut drawn[usize::from(selected)], c.x);
            if !shows && !boxed {
                continue;
            }
            let kr = KeyRef::new(path.clone(), attr, *t);
            if collect {
                let hit = Rect::from_center_size(c, mark.hit);
                key_rects.push((hit, kr.clone()));
            }
            if shows {
                let mut center = c;
                let mut ink = key_ink(selected);
                if let Some(motion) = &mut self.peer_motion {
                    marks.tint = motion.key(&kr, index, shown.is_empty(), &mut center, &mut ink);
                }
                if self.display.indices {
                    p.text(
                        center,
                        Align2::CENTER_CENTER,
                        (index + 1).to_string(),
                        theme::small(),
                        ink,
                    );
                } else if mark.custom {
                    paint_key_with_ink(&p, center, k, ink);
                } else {
                    marks.key(
                        &p,
                        center,
                        k,
                        selected,
                        prev,
                        keys.peek().map(|(_, (_, next))| *next),
                    );
                }
                shown.push((kr, k, ct, c));
            }
        }
        marks.paint(&p);
        for (i, (kr, k, ct, c)) in shown.iter().enumerate() {
            let (kr, ct, c, t) = (kr.clone(), *ct, *c, kr.time);
            let selected = selected_times.contains(&t);
            #[cfg(test)]
            self.last_keys.push((kr.clone(), c));
            // As close as they are, each answers for its own part of the row.
            let mut hit = Rect::from_center_size(c, mark.hit);
            if many {
                let limit = mark.hit.x * 0.5;
                let half = |other: Option<usize>| {
                    let other = other.and_then(|i| shown.get(i));
                    other.map_or(limit, |o| ((o.3.x - c.x).abs() / 2.0).min(limit))
                };
                hit.min.x = c.x - half(i.checked_sub(1));
                hit.max.x = c.x + half(Some(i + 1));
            }
            let id = ui.id().with(("key", path.as_str(), attr, t.0));
            // (Or whose menu is open: the pointer is in that.)
            let menu = || menus && egui::Popup::is_id_open(ui.ctx(), id.with("popup"));
            if many && !near(c) && !menu() {
                continue;
            }
            let sense = if locked {
                Sense::hover()
            } else {
                Sense::click_and_drag()
            };
            let resp = ui.interact(hit, id, sense).labeled_toggle(
                egui::WidgetType::Button,
                &bae_ui::a11y::context(&[prop_name, tr("Keyframe"), &common::timecode(info, ct)]),
                selected,
            );
            if resp.clicked() {
                let mods = ui.input(|i| i.modifiers);
                if mods.command {
                    // Cmd/Ctrl-click converts the interpolation (AE-ANI-049).
                    let keys = clicked_set(&session.lock().selected_keys, &kr);
                    let edits = click_conversion(k, &keys, mods.alt);
                    cx.invoke_with("key.edit", json!({ "edits": edits }));
                } else if mods.alt && !mods.shift {
                    // AE: Alt/Option-click two keyframes: the Info panel shows
                    // the duration between them; the selection stays.
                    if let Some(prev) = self.alt_clicked_key.replace(ct)
                        && prev != ct
                    {
                        let mut s = session.lock();
                        let d = common::duration_code(info, Time((ct.0 - prev.0).abs()));
                        s.info.note = Some((
                            s.selected_layers.clone(),
                            format!("{}\n{d}", tr("Duration between keyframes:")),
                        ));
                    }
                } else {
                    select_key(&mut session.lock(), layer, kr.clone(), mods.shift);
                }
            }
            // AE: double-click a keyframe to type its value (whatever the
            // current time); an Audio Levels keyframe brings up the Audio panel.
            if bae_ui::clicks::double_clicked(&resp) {
                let plain = ui.input(|i| i.modifiers.is_none());
                let kind = crate::dialogs::TransformKind::of_attr(attr)
                    .filter(|_| plain && query::is_layer(stage, path) && !locked);
                if attr == "audio:levels" && plain {
                    cx.open_panel("audio");
                } else if attr == "time_remap" && plain && !locked {
                    session.lock().key_dialog = KeyDialog::remap(stage, &kr);
                } else if let Some(kind) = kind {
                    crate::dialogs::transform_value(
                        cx,
                        &info.path,
                        std::slice::from_ref(path),
                        ct,
                        kind,
                        Some(attr),
                    );
                } else {
                    session.lock().set_time(info, ct);
                }
            }
            if !locked
                && resp.is_pointer_button_down_on()
                && ui.input(|i| i.pointer.primary_pressed())
            {
                self.pressed_key = Some((id, kr.clone(), stage.revision()));
            }
            // Press and motion may also arrive together, without a preceding frame.
            if resp.drag_started_by(egui::PointerButton::Primary)
                && self.drag.is_none()
                && let Some(pos) = ui
                    .input(|i| i.pointer.press_origin())
                    .or(resp.interact_pointer_pos())
            {
                self.begin_keys(ui, session, layer, kr.clone(), pos);
            }
            crate::common::context_menu(&resp, &mut |ui| {
                if !session.lock().selected_keys.contains(&kr) {
                    select_key(&mut session.lock(), layer, kr.clone(), false);
                }
                menus::key_menu(ui, cx, session, &kr);
            });
        }
    }

    pub(super) fn start_key_drag(&mut self, ui: &Ui, stage: &Stage, session: &SharedSession) {
        if self.pressed_key.is_none() {
            return;
        }
        if ui.input(|i| !i.pointer.primary_down() || i.pointer.primary_pressed()) {
            self.pressed_key = None;
        } else if let Some(started) = ui.ctx().drag_started_id()
            && let Some((id, key, revision)) = self.pressed_key.take()
            && id == started
            && revision == stage.revision()
            && self.drag.is_none()
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
            && let Some(layer) = query::owning_layer(stage, &key.path)
        {
            self.begin_keys(ui, session, &layer, key, origin);
        }
    }

    fn begin_keys(
        &mut self,
        ui: &Ui,
        session: &SharedSession,
        layer: &PrimPath,
        grabbed: KeyRef,
        origin: Pos2,
    ) {
        let mut s = session.lock();
        if !s.selected_keys.contains(&grabbed) {
            select_key(&mut s, layer, grabbed.clone(), false);
        }
        crate::drag_feedback::keys(ui, grabbed.clone(), origin, s.selected_keys.len());
        // AE decides at mouse-down: Alt pressed later still moves.
        self.drag = Some(Drag::Keys {
            origin: origin.x,
            keys: Arc::new(KeySelection::new(s.selected_keys.clone())),
            grabbed,
            scale: self.press_mods.alt,
        });
        self.pressed_key = None;
    }

    /// Where the keyframe drag puts the keyframes with the pointer at `pointer_x`
    /// (Shift held: snapping). `rows` are the shown rows: their keyframes and layers
    /// are the snap targets.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn plan_key_drag(
        &self,
        stage: &Stage,
        info: &CompInfo,
        axis: &TimeAxis,
        rows: &[Row],
        paths: &[PrimPath],
        now: Time,
        pointer_x: Option<f32>,
        shift: bool,
    ) -> Option<KeyPlan> {
        let Some(Drag::Keys {
            origin,
            keys,
            grabbed,
            scale,
        }) = &self.drag
        else {
            return None;
        };
        let frame = info.frame_duration();
        let g0 = query::to_comp_time(stage, &grabbed.path, grabbed.time);
        let x = pointer_x.unwrap_or(*origin);
        let raw = Time((f64::from(x - origin) * axis.per_point()) as i64);
        // A preset can leave a key between frames. Snap its destination, not
        // the distance travelled. Leave clicks and vertical drags untouched.
        let mut delta = if raw == Time::ZERO {
            Time::ZERO
        } else {
            crate::graph::round_frame(info, g0 + raw) - g0
        };
        let mut snap_x = None;
        if shift && raw != Time::ZERO {
            let dragged: HashSet<&KeyRef> = keys.all.iter().collect();
            let mut targets = vec![
                now,
                Time::ZERO,
                info.duration,
                info.work_area.start,
                info.work_area.end,
            ];
            let markers = bae_motion::markers::markers_of(stage, &info.path);
            targets.extend(
                markers
                    .iter()
                    .map(|(m, t)| query::to_comp_time(stage, m, *t)),
            );
            targets.extend(shown_times(stage, rows, paths, &dragged));
            let tol = Time((f64::from(SNAP_PX) * axis.per_point()) as i64);
            if let Some(t) = crate::graph::snap_to(g0 + raw, &targets, tol) {
                delta = t - g0;
                snap_x = Some(axis.x(t));
            }
        }
        let mut factor = None;
        if *scale && raw != Time::ZERO {
            let times: Vec<Time> = keys
                .all
                .iter()
                .map(|k| query::to_comp_time(stage, &k.path, k.time))
                .collect();
            let lo = times.iter().copied().min().unwrap_or(g0);
            let hi = times.iter().copied().max().unwrap_or(g0);
            // Only the first or last keyframe scales; the other end stays.
            if hi > lo && (g0 == lo || g0 == hi) {
                let anchor = if g0 == hi { lo } else { hi };
                let mut to = g0 + delta;
                to = if g0 > anchor {
                    to.max(anchor + frame)
                } else {
                    to.min(anchor - frame)
                };
                delta = to - g0;
                factor = Some((anchor, (to - anchor).0 as f64 / (g0 - anchor).0 as f64));
            }
        }
        Some(KeyPlan {
            keys: keys.clone(),
            delta,
            scale: factor,
            snap_x,
        })
    }

    /// Use one move for a shared offset, or one edit for scaling and mixed
    /// stretches. The selection follows the keys in either case.
    pub(super) fn commit_key_drag(
        &self,
        cx: &mut PanelContext<'_>,
        session: &SharedSession,
        plan: &KeyPlan,
    ) {
        let stage = cx.stage;
        let Some(first) = plan.keys.all.first() else {
            return;
        };
        if plan.delta == Time::ZERO {
            return;
        }
        let kd = plan.key_time(stage, first) - first.time;
        // A shared comp offset need not be a shared layer-time offset.
        let moved: Vec<KeyRef> = if plan.scale.is_some()
            || plan.keys.groups.iter().skip(1).any(|g| {
                let k = &plan.keys.all[g[0]];
                plan.key_time(stage, k) - k.time != kd
            }) {
            let edits: Vec<KeyEdit> = plan
                .keys
                .all
                .iter()
                .filter_map(|k| {
                    let nt = plan.key_time(stage, k);
                    (nt != k.time).then(|| {
                        let mut e = KeyEdit::new(k.clone());
                        e.time = Some(nt);
                        e
                    })
                })
                .collect();
            if edits.is_empty() {
                return;
            }
            cx.invoke_with("key.edit", json!({ "edits": edits }));
            plan.keys
                .all
                .iter()
                .map(|k| KeyRef::new(k.path.clone(), k.attr.clone(), plan.key_time(stage, k)))
                .collect()
        } else {
            if kd == Time::ZERO {
                return;
            }
            cx.invoke_with("key.move", json!({"keys": plan.keys.all, "delta": kd}));
            plan.keys
                .all
                .iter()
                .map(|k| KeyRef::new(k.path.clone(), k.attr.clone(), k.time + kd))
                .collect()
        };
        let mut s = session.lock();
        if let Some(k) = s.key_preview.as_mut().filter(|k| k.owner == "bars") {
            k.committed = Some((stage.revision(), std::time::Instant::now()));
        }
        s.expect(crate::session::Pending::Keys(moved.clone()));
        s.selected_keys = moved;
    }
}
