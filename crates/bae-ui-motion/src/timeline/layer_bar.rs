//! Layer duration bars (AE-UI-066 / -068): drag the body to move the selected
//! layers, an end to trim them; layers with a time-based source show their untrimmed
//! source as a pale bar, and dragging it slip-edits (Alt-dragging the bar moves it,
//! as in AE 26). Shift
//! snaps the moving edge to the CTI, the work area, the comp's ends, other layers'
//! In / Out points, keyframes and markers. An end lands on a frame of the comp, whatever
//! it was between two of them (AE: footage of another frame rate ends there). One command
//! on release.

use bae_motion::layer::slip_limit;
use bae_motion::markers::markers_of;

use super::*;
use bae_ui::skin::{Bar, SkinStyle};
use std::cell::Cell;

pub(super) const GRIP: f32 = 5.;
pub(super) const NARROW: f32 = 40.;

// Narrow durations need enough room for a move. Never round a grip up
// past 15% of the bar. Below 12 points, trim only from outside.
pub(super) fn grip_inside(width: f32, wide: f32) -> f32 {
    if width < 12. {
        0.
    } else if width < NARROW {
        (width * 0.15).floor().min(wide)
    } else {
        wide
    }
}

pub(super) fn trim_edge(full: Rect, graph: Rect, x: f32) -> Option<bool> {
    // The viewport clips the painting, never the actual edit points.
    let out = x >= full.center().x;
    let edge = if out { full.right() } else { full.left() };
    let depth = if out { edge - x } else { x - edge };
    let inside = grip_inside(full.width(), GRIP);
    let in_grip = if full.width() < NARROW {
        depth < inside
    } else {
        depth <= inside
    };
    (graph.x_range().contains(edge) && depth >= -GRIP && in_grip).then_some(out)
}

pub(super) fn trim_cursor(ui: &Ui, out: bool) {
    if !bae_ui::cursor::set(ui.ctx(), bae_ui::cursor::Shape::Trim { out }) {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
    }
}

type PaintBar = fn(&egui::Painter, Rect, Color32, bool, f32);

thread_local! {
    static PAINT: Cell<(PaintBar, f32)> = const { Cell::new((bevel, 0.)) };
    static INSET: Cell<f32> = const { Cell::new(0.) };
}

pub(super) fn bind(style: SkinStyle) {
    let timeline = style.timeline;
    let paint: PaintBar = match timeline.bar {
        Bar::Bevel if timeline.bar_radius > 0. => rounded_bevel,
        Bar::Bevel => bevel,
        Bar::Flat => flat,
        Bar::Outline => outline,
    };
    PAINT.set((paint, timeline.bar_radius));
    // Split the extra height between the bar and its margins. A 25 pt row
    // has a 20 pt bar, two 2 pt margins and the original 1 pt separator.
    INSET.set((timeline.row_height - ROW_H) * 0.25);
}

/// Used by visible bars and virtualized rows during marquee autoscroll.
pub(super) fn bar_bounds(start: f32, end: f32, top: f32, bottom: f32) -> Rect {
    let inset = INSET.get();
    Rect::from_min_max(pos2(start, top + inset), pos2(end, bottom - 1. - inset))
}

fn flat(p: &egui::Painter, bar: Rect, c: Color32, _: bool, radius: f32) {
    p.rect_filled(bar, radius, c);
}

fn outline(p: &egui::Painter, bar: Rect, c: Color32, selected: bool, radius: f32) {
    let stroke = Stroke::new(if selected { 2. } else { 1. }, c);
    p.rect_stroke(bar, radius, stroke, egui::StrokeKind::Inside);
}

fn bevel(p: &egui::Painter, bar: Rect, c: Color32, selected: bool, _: f32) {
    p.rect_filled(bar, 0.0, c);
    bevel_edges(p, bar, c, selected);
}

// Selected precomps and video in Classic have fine grain and darken slightly
// from top to bottom. Tint a single repeating tile with the actual label.
fn selected_media(p: &egui::Painter, bar: Rect, c: Color32) {
    let ctx = p.ctx();
    let key = egui::Id::new("timeline.media.grain");
    let texture = ctx
        .data(|d| d.get_temp::<egui::TextureHandle>(key))
        .unwrap_or_else(|| {
            let mut state = 17_u32;
            let pixels = (0..64 * 16)
                .map(|i| {
                    state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                    let grain = ((state >> 24) % 25) as u8;
                    Color32::from_gray(230 - 2 * (i / 64) as u8 + grain)
                })
                .collect();
            let tile = ctx.load_texture(
                "timeline.media.grain",
                egui::ColorImage::new([64, 16], pixels),
                egui::TextureOptions::NEAREST_REPEAT,
            );
            ctx.data_mut(|d| d.insert_temp(key, tile.clone()));
            tile
        });
    let uv = Rect::from_min_size(
        Pos2::ZERO,
        vec2(bar.width() * p.pixels_per_point() / 64., 1.),
    );
    p.image(texture.id(), bar, uv, theme::brighten(c, 6));
    bevel_edges(p, bar, c, true);
}

fn rounded_bevel(p: &egui::Painter, bar: Rect, c: Color32, selected: bool, radius: f32) {
    p.rect_filled(bar, radius, c);
    let inset = radius.min(bar.width() * 0.5);
    bevel_edges(p, bar.shrink2(vec2(inset, 0.)), c, selected);
}

fn bevel_edges(p: &egui::Painter, bar: Rect, c: Color32, selected: bool) {
    let top = theme::lerp(c, Color32::WHITE, if selected { 0.35 } else { 0.02 });
    p.hline(bar.x_range(), bar.top() + 0.5, Stroke::new(1.0, top));
    p.hline(
        bar.x_range(),
        bar.bottom() - 0.5,
        Stroke::new(1.0, theme::lerp(c, Color32::BLACK, 0.2)),
    );
}

/// Snapping distance (points).
pub(super) const SNAP_PX: f32 = 8.0;
/// The pale slip-edit bar.
const SOURCE_BAR: Color32 = Color32::from_rgba_premultiplied(70, 70, 70, 140);

/// Where a bar drag puts things this frame: the comp-time offset (whole frames,
/// snapped, or clamped for a slip) and the snap target's x.
#[derive(Clone, Copy, Debug)]
pub(super) struct BarPlan {
    pub(super) delta: Time,
    pub(super) snap_x: Option<f32>,
}

/// Snap targets for bar edges: everything except the dragged layers.
pub(super) fn bar_targets(
    stage: &Stage,
    info: &CompInfo,
    now: Time,
    exclude: &[PrimPath],
) -> Vec<Time> {
    let mut out = vec![
        now,
        Time::ZERO,
        info.duration,
        info.work_area.start,
        info.work_area.end,
    ];
    for (m, t) in markers_of(stage, &info.path) {
        out.push(query::to_comp_time(stage, &m, t));
    }
    for l in query::comp_layers(stage, &info.path) {
        if exclude.contains(&l) {
            continue;
        }
        let t = query::layer_timing(stage, &l);
        out.push(t.in_point);
        out.push(t.out_point);
        out.extend(crate::actions::layer_key_times(stage, &l));
        for (m, t) in markers_of(stage, &l) {
            out.push(query::to_comp_time(stage, &m, t));
        }
    }
    out
}

impl TimelinePanel {
    /// One horizontal point means one frame or one percentage point, independent
    /// of timeline zoom. The two edges use the same source limits as a bar trim.
    fn scrubbed(
        stage: &Stage,
        info: &CompInfo,
        layer: &PrimPath,
        column: Column,
        d: Time,
        mut t: bae_anim::LayerTiming,
    ) -> bae_anim::LayerTiming {
        let frame = info.frame_duration();
        let (a, b) = (t.in_point, t.out_point);
        match column {
            Column::In | Column::Out => {
                let end = column == Column::Out;
                let to = Self::trimmed(info, (a, b), Self::trim_bounds(stage, layer), end, d);
                if end {
                    t.out_point = to
                } else {
                    t.in_point = to
                }
                t
            }
            Column::Duration | Column::Stretch if b > a => {
                let old = t.stretch_percent();
                let s = if column == Column::Duration {
                    // AE counts the landing frame in either direction.
                    // An eight-second span at 25 fps becomes 181 or 221 frames at +/-20.
                    let span = b - a;
                    let length =
                        (span + d + if d != Time::ZERO { frame } else { Time::ZERO }).max(frame);
                    old * length.0 as f64 / span.0 as f64
                } else {
                    old + (d.0 / frame.0) as f64
                };
                let factor = if s == 0.0 {
                    old.signum()
                } else {
                    s.signum() * s.abs().clamp(1.0, 9900.0)
                };
                bae_motion::time::stretched(t, factor, a)
            }
            _ => t,
        }
    }

    pub(super) fn cell_timing(
        &self,
        stage: &Stage,
        info: &CompInfo,
        layer: &PrimPath,
    ) -> bae_anim::LayerTiming {
        let t = query::layer_timing(stage, layer);
        if let (Some(Drag::TimeCell { column, layers, .. }), Some(plan)) =
            (&self.drag, self.bar_plan)
            && plan.delta != Time::ZERO
            && layers.contains(layer)
        {
            return Self::scrubbed(stage, info, layer, *column, plan.delta, t);
        }
        t
    }

    /// The comp-time span a trim may reach: the untrimmed source of a
    /// time-based layer, unlimited once Time Remap is on (AE).
    fn trim_bounds(stage: &Stage, layer: &PrimPath) -> (Time, Time) {
        match source_bar(stage, layer) {
            Some((s, e)) => (s, e),
            None => (Time::MIN, Time::MAX),
        }
    }

    /// Where a trim by `d` puts an end of the span `(a, b)`: on a frame, one frame from the
    /// other end at least, and within `bounds`, the source.
    fn trimmed(
        info: &CompInfo,
        (a, b): (Time, Time),
        bounds: (Time, Time),
        end: bool,
        d: Time,
    ) -> Time {
        let frame = info.frame_duration();
        match end {
            _ if d == Time::ZERO => [a, b][usize::from(end)],
            false => info.nearest_frame(a + d).min(b - frame).max(bounds.0),
            true => info.nearest_frame(b + d).max(a + frame).min(bounds.1),
        }
    }

    /// The bar drag's offset this frame (computed once, before the rows draw).
    pub(super) fn plan_bar_drag(
        &self,
        stage: &Stage,
        info: &CompInfo,
        axis: &TimeAxis,
        now: Time,
        pointer_x: Option<f32>,
        shift: bool,
    ) -> Option<BarPlan> {
        let timing = |l: &PrimPath| query::layer_timing(stage, l);
        let (origin, layers, edges): (f32, Vec<PrimPath>, Vec<Time>) = match &self.drag {
            Some(Drag::TimeCell { origin, .. }) => {
                let steps = (pointer_x.unwrap_or(*origin) - origin).round() as i64;
                return Some(BarPlan {
                    delta: Time(steps * info.frame_duration().0),
                    snap_x: None,
                });
            }
            Some(Drag::Move { origin, layers }) => (
                *origin,
                layers.clone(),
                layers
                    .iter()
                    .flat_map(|l| {
                        let t = timing(l);
                        [t.in_point, t.out_point]
                    })
                    .collect(),
            ),
            Some(Drag::TrimIn {
                origin,
                layer,
                layers,
            }) => (*origin, layers.clone(), vec![timing(layer).in_point]),
            Some(Drag::TrimOut {
                origin,
                layer,
                layers,
            }) => (*origin, layers.clone(), vec![timing(layer).out_point]),
            Some(Drag::Slip { origin, layers }) => (*origin, layers.clone(), Vec::new()),
            _ => return None,
        };
        let frame = info.frame_duration();
        let raw = Time((f64::from(pointer_x.unwrap_or(origin) - origin) * axis.per_point()) as i64);
        let mut plan = BarPlan {
            delta: Time((raw.0 as f64 / frame.0 as f64).round() as i64 * frame.0),
            snap_x: None,
        };
        if shift && !edges.is_empty() {
            let targets = bar_targets(stage, info, now, &layers);
            let tol = Time((f64::from(SNAP_PX) * axis.per_point()) as i64);
            let mut best: Option<(i64, Time, Time)> = None;
            for e in &edges {
                if let Some(t) = crate::graph::snap_to(*e + raw, &targets, tol) {
                    let t = info.nearest_frame(t);
                    let dist = (t - (*e + raw)).0.abs();
                    if best.is_none_or(|(d, _, _)| dist < d) {
                        best = Some((dist, t - *e, t));
                    }
                }
            }
            if let Some((_, d, t)) = best {
                plan.delta = d;
                plan.snap_x = Some(axis.x(t));
            }
        }
        if let Some(Drag::Slip { layers, .. }) = &self.drag {
            // As far as one of them goes.
            let limits = layers.iter().map(|l| slip_limit(stage, l, plan.delta));
            plan.delta = limits.max_by_key(|d| d.0.abs()).unwrap_or(Time::ZERO);
        }
        Some(plan)
    }

    /// Use the same stored span as layer.shift_time and the same source
    /// bounds as layer.trim. Only the release writes to the stage.
    pub(super) fn bar_preview(
        &self,
        stage: &Stage,
        info: &CompInfo,
        session: &crate::session::SharedSession,
    ) -> Vec<bae_anim::AttrOverride> {
        let mut out = Vec::new();
        let Some(plan) = self.bar_plan.filter(|p| p.delta != Time::ZERO) else {
            return out;
        };
        use bae_model::Value;
        let mut put = |layer: &PrimPath, attr: &str, value: Value| {
            out.push(bae_anim::AttrOverride {
                prim: layer.clone(),
                attr: attr.into(),
                spec: bae_model::AttrSpec::with_value(value),
            });
        };
        match &self.drag {
            Some(Drag::TimeCell { column, layers, .. }) => {
                for layer in layers {
                    let t = Self::scrubbed(
                        stage,
                        info,
                        layer,
                        *column,
                        plan.delta,
                        query::layer_timing(stage, layer),
                    );
                    if *column != Column::Out {
                        put(layer, "in_point", Value::Time(t.in_point));
                    }
                    if *column != Column::In {
                        put(layer, "out_point", Value::Time(t.out_point));
                    }
                    if matches!(column, Column::Duration | Column::Stretch) {
                        put(layer, "start_time", Value::Time(t.start_time));
                        put(layer, "stretch", Value::Float(t.stretch));
                    }
                }
            }
            Some(Drag::Move { layers, .. }) => {
                for layer in layers {
                    let t = query::stored_timing(stage, layer);
                    put(layer, "start_time", Value::Time(t.start_time + plan.delta));
                    put(layer, "in_point", Value::Time(t.in_point + plan.delta));
                    put(layer, "out_point", Value::Time(t.out_point + plan.delta));
                }
            }
            Some(Drag::TrimIn { layers, .. } | Drag::TrimOut { layers, .. }) => {
                let end = matches!(self.drag, Some(Drag::TrimOut { .. }));
                for layer in layers {
                    let t = query::layer_timing(stage, layer);
                    let span = (t.in_point.min(t.out_point), t.in_point.max(t.out_point));
                    let to =
                        Self::trimmed(info, span, Self::trim_bounds(stage, layer), end, plan.delta);
                    put(
                        layer,
                        if end { "out_point" } else { "in_point" },
                        Value::Time(to),
                    );
                }
            }
            Some(Drag::Slip { layers, .. }) => {
                let keys = session.lock().selected_keys.clone();
                for layer in layers {
                    let d = slip_limit(stage, layer, plan.delta);
                    if d != Time::ZERO {
                        let t = query::layer_timing(stage, layer);
                        out.push(bae_anim::AttrOverride {
                            prim: layer.clone(),
                            attr: "start_time".into(),
                            spec: bae_model::AttrSpec::with_value(bae_model::Value::Time(
                                t.start_time + d,
                            )),
                        });
                        out.extend(bae_motion::layer::slipped_keys(stage, layer, d, &keys));
                    }
                }
            }
            _ => {}
        }
        out
    }

    /// Commit a bar or time cell drag in one undo step.
    pub(super) fn commit_bar_drag(
        &self,
        cx: &mut PanelContext<'_>,
        session: &SharedSession,
        info: &CompInfo,
        drag: &Drag,
        plan: BarPlan,
    ) {
        let d = plan.delta;
        if d == Time::ZERO {
            return;
        }
        let stage = cx.stage;
        if let Some(k) = session
            .lock()
            .key_preview
            .as_mut()
            .filter(|k| k.owner == "bars")
        {
            k.committed = Some((stage.revision(), std::time::Instant::now()));
        }
        match drag {
            Drag::TimeCell { column, layers, .. } => cx.one_step(|cx| {
                for layer in layers {
                    let old = query::layer_timing(stage, layer);
                    let t = Self::scrubbed(stage, info, layer, *column, d, old);
                    if t == old {
                        continue;
                    }
                    match column {
                        Column::In => cx.invoke_with(
                            "layer.trim",
                            json!({"layers":[layer], "in_point":t.in_point}),
                        ),
                        Column::Out => cx.invoke_with(
                            "layer.trim",
                            json!({"layers":[layer], "out_point":t.out_point}),
                        ),
                        _ => cx.invoke_with(
                            "layer.time_stretch",
                            json!({"layers":[layer], "stretch":t.stretch}),
                        ),
                    }
                }
            }),
            Drag::Move { layers, .. } => {
                cx.invoke_with("layer.shift_time", json!({"layers": layers, "delta": d}));
            }
            // Each by as much, as far as it goes (AE 26.2.1): one that is down to a frame
            // or at the end of its source stays there, the others go on.
            Drag::TrimIn { layers, .. } | Drag::TrimOut { layers, .. } => cx.one_step(|cx| {
                let edge = match drag {
                    Drag::TrimIn { .. } => "in_point",
                    _ => "out_point",
                };
                for layer in layers {
                    let t = query::layer_timing(stage, layer);
                    let (a, b) = (t.in_point.min(t.out_point), t.in_point.max(t.out_point));
                    let bounds = Self::trim_bounds(stage, layer);
                    let end = matches!(drag, Drag::TrimOut { .. });
                    let from = if end { b } else { a };
                    let to = Self::trimmed(info, (a, b), bounds, end, d);
                    if from != to {
                        cx.invoke_with("layer.trim", json!({"layers": [layer], edge: to}));
                    }
                }
            }),
            Drag::Slip { layers, .. } => {
                // Selected keyframes move with the source (AE).
                let keys: Vec<KeyRef> = session
                    .lock()
                    .selected_keys
                    .iter()
                    .filter(|k| {
                        query::owning_layer(stage, &k.path).is_some_and(|l| layers.contains(&l))
                    })
                    .cloned()
                    .collect();
                cx.invoke_with(
                    "layer.slip",
                    json!({"layers": layers, "delta": d, "keys": keys}),
                );
            }
            _ => {}
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn layer_bar(
        &mut self,
        ui: &Ui,
        cx: &mut PanelContext<'_>,
        session: &SharedSession,
        info: &CompInfo,
        axis: &TimeAxis,
        layer: &PrimPath,
        layer_ctx: &str,
        rect: Rect,
        selected: bool,
    ) {
        let stage = cx.stage;
        let timing = self.cell_timing(stage, info, layer);
        let (mut a, mut b) = (
            timing.in_point.min(timing.out_point),
            timing.in_point.max(timing.out_point),
        );
        let mut source = source_bar(stage, layer);
        let bounds = source.unwrap_or((Time::MIN, Time::MAX));
        // Live preview of a bar drag.
        if let Some(plan) = self.bar_plan {
            let d = plan.delta;
            match &self.drag {
                Some(Drag::Move { layers, .. }) if layers.contains(layer) => {
                    a += d;
                    b += d;
                    source = source.map(|(s, e)| (s + d, e + d));
                }
                Some(Drag::TrimIn { layers, .. }) if layers.contains(layer) => {
                    a = Self::trimmed(info, (a, b), bounds, false, d);
                }
                Some(Drag::TrimOut { layers, .. }) if layers.contains(layer) => {
                    b = Self::trimmed(info, (a, b), bounds, true, d);
                }
                Some(Drag::Slip { layers, .. }) if layers.contains(layer) => {
                    let d = slip_limit(stage, layer, d);
                    source = source.map(|(s, e)| (s + d, e + d));
                }
                _ => {}
            }
        }
        let graph = Rect::from_min_max(pos2(axis.left, rect.top()), rect.max);
        let full = bar_bounds(axis.x(a), axis.x(b), rect.top(), rect.bottom());
        let bar = full.intersect(graph);
        let locked = query::is_locked(stage, layer);
        // The pale slip-edit bar over the untrimmed source (time-based sources).
        if let Some((s, e)) = source {
            let pale = Rect::from_min_max(
                pos2(axis.x(s), rect.top() + 4.0),
                pos2(axis.x(e), rect.bottom() - 4.0),
            )
            .intersect(graph);
            if pale.width() > 0.0 {
                ui.painter()
                    .with_clip_rect(graph)
                    .rect_filled(pale, 1.0, SOURCE_BAR);
                // The parts outside the bar take the slip drag.
                for (i, part) in [
                    Rect::from_min_max(pale.min, pos2(bar.left().min(pale.right()), pale.bottom())),
                    Rect::from_min_max(pos2(bar.right().max(pale.left()), pale.top()), pale.max),
                ]
                .into_iter()
                .enumerate()
                {
                    if part.width() <= 0.5 {
                        continue;
                    }
                    let resp = ui
                        .interact(
                            part,
                            ui.id().with(("slip", layer.as_str(), i)),
                            Sense::drag(),
                        )
                        .labeled(
                            egui::WidgetType::Other,
                            &bae_ui::a11y::context(&[layer_ctx, tr("Slip Edit")]),
                        );
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(CursorIcon::Grab);
                    }
                    if resp.drag_started_by(egui::PointerButton::Primary)
                        && !locked
                        && let Some(p) = ui
                            .input(|i| i.pointer.press_origin())
                            .or(resp.interact_pointer_pos())
                    {
                        if !selected {
                            select_layer(session, stage, layer, egui::Modifiers::NONE);
                        }
                        self.drag = Some(slip_drag(
                            stage,
                            p.x,
                            session.lock().selected_layers.clone(),
                        ));
                    }
                }
            }
        }
        if bar.width() <= 0.0 {
            return;
        }
        self.bars.push((bar, layer.clone()));
        #[cfg(test)]
        self.last_bars.push((layer.clone(), bar));
        {
            let mut c = theme::layer_bar_color(label_of(stage, layer), selected);
            let bar = if let Some(motion) = &mut self.peer_motion {
                motion.bar(layer, bar, &mut c)
            } else {
                bar
            };
            let p = ui.painter().with_clip_rect(graph.union(bar));
            if selected
                && bar.height() > 0.
                && !theme::skin_style().custom
                && frame_blending_switch(stage, layer).is_some()
            {
                selected_media(&p, bar, c);
            } else if bar.height() > 0. {
                let (paint, radius) = PAINT.get();
                paint(&p, bar, c, selected, radius);
            }
            if bar.width() >= 12. {
                for (beyond, edge, dx) in [
                    (full.left() < graph.left(), bar.left(), 1.),
                    (full.right() > graph.right(), bar.right(), -1.),
                ] {
                    if beyond {
                        let tip = pos2(edge + dx, bar.center().y);
                        for y in [-3., 3.] {
                            p.line_segment(
                                [tip, tip + vec2(4. * dx, y)],
                                Stroke::new(1.5, color::APP_BG),
                            );
                        }
                    }
                }
            }
        }
        let trim = |x: f32| trim_edge(full, graph, x);
        // An edge is caught from just outside the bar, too.
        let resp = ui
            .interact(
                bar.expand2(vec2(GRIP, 0.0)).intersect(graph),
                ui.id().with(("bar", layer.as_str())),
                Sense::click_and_drag(),
            )
            .labeled_toggle(
                egui::WidgetType::Other,
                &bae_ui::a11y::context(&[layer_ctx, tr("Duration Bar")]),
                selected,
            );
        // AE 26 (#185): Pan Behind slips the trimmed body. Alt still moves it.
        let slip = !locked
            && (resp.hovered() || resp.drag_started())
            && source.is_some_and(|(start, end)| start < a || end > b)
            && !ui.input(|i| i.modifiers.alt)
            && crate::tools::shared(cx.resources).current() == crate::tools::Tool::PanBehind;
        let press = if resp.drag_started_by(egui::PointerButton::Primary) && !locked {
            ui.input(|i| i.pointer.press_origin())
                .or(resp.interact_pointer_pos())
        } else {
            None
        };
        let edge = if let Some(p) = press {
            trim(p.x)
        } else if resp.dragged() {
            // A live trim has already moved the edge away from the press.
            match self.drag {
                Some(Drag::TrimIn { .. }) => Some(false),
                Some(Drag::TrimOut { .. }) => Some(true),
                _ => None,
            }
        } else {
            resp.hover_pos().and_then(|p| trim(p.x))
        };
        if let Some(out) = edge
            && !locked
        {
            trim_cursor(ui, out);
        } else if slip {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
        if resp.clicked() {
            select_layer(session, stage, layer, ui.input(|i| i.modifiers));
        }
        if selected {
            bae_ui::suite::Source::Bar.locate(ui.ctx(), layer, bar.intersect(graph));
        }
        if bae_ui::clicks::double_clicked(&resp)
            && (ui.input(|i| i.modifiers.alt)
                || !crate::layer_panel::expand(
                    cx,
                    layer,
                    bar.intersect(graph),
                    bae_ui::suite::Source::Bar,
                ))
        {
            crate::layer_panel::open_clicked(
                cx,
                session,
                layer,
                ui.input(|i| i.modifiers.alt),
                crate::tools::shared(cx.resources).current(),
            );
        }
        // Right-click: the layer context menu (as on the layer name).
        let mut menu_out = None;
        crate::common::context_menu(&resp, &mut |ui| {
            if !session.lock().selected_layers.contains(layer) {
                select_layer(session, stage, layer, egui::Modifiers::NONE);
            }
            menu_out = menus::layer_menu(ui, cx, session, layer);
        });
        if menu_out == Some(menus::LayerMenuOut::Rename) {
            self.rename = Some((layer.clone(), query::display_name_of(stage, layer)));
        }
        // A locked layer's bar does not move or trim (AE). The drag starts where the
        // button went down.
        if let Some(p) = press {
            if !selected {
                select_layer(session, stage, layer, egui::Modifiers::NONE);
            }
            let (origin, layer) = (p.x, layer.clone());
            let layers = session.lock().selected_layers.clone();
            self.drag = Some(match edge {
                Some(false) => Drag::TrimIn {
                    origin,
                    layer,
                    layers,
                },
                Some(true) => Drag::TrimOut {
                    origin,
                    layer,
                    layers,
                },
                _ if slip => slip_drag(stage, origin, layers),
                _ => Drag::Move { origin, layers },
            });
        }
    }
}

fn slip_drag(stage: &Stage, origin: f32, mut layers: Vec<PrimPath>) -> Drag {
    layers.retain(|l| !query::is_locked(stage, l) && source_bar(stage, l).is_some());
    Drag::Slip { origin, layers }
}

/// The pale slip-edit bar of a time-based layer (its untrimmed source in comp
/// time); none once Time Remap is on, when the layer can run past its source.
fn source_bar(stage: &Stage, layer: &PrimPath) -> Option<(Time, Time)> {
    if bool_attr(stage, layer, "time_remap_enabled") {
        return None;
    }
    query::source_span(stage, layer)
}
