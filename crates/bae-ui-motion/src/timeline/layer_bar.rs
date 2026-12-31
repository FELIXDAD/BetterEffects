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
                    // AE 26.2.1: extending an eight-second span by 10/20 points
                    // includes the landing frame (11/21 additional frames).
                    let span = b - a;
                    let length =
                        (span + d + if d > Time::ZERO { frame } else { Time::ZERO }).max(frame);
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
        let bounds = Self::trim_bounds(stage, layer);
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
        // AE: the bar fills the row down to its rule.
        let bar = Rect::from_min_max(
            pos2(axis.x(a), rect.top()),
            pos2(axis.x(b), rect.bottom() - 1.0),
        )
        .intersect(graph);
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
        let c = theme::layer_bar_color(label_of(stage, layer), selected);
        let p = ui.painter().with_clip_rect(graph);
        p.rect_filled(bar, 0.0, c);
        // AE's bevel: a lighter top edge (much lighter when selected), a darker
        // bottom edge.
        let top = theme::lerp(c, Color32::WHITE, if selected { 0.35 } else { 0.02 });
        p.hline(bar.x_range(), bar.top() + 0.5, Stroke::new(1.0, top));
        p.hline(
            bar.x_range(),
            bar.bottom() - 0.5,
            Stroke::new(1.0, theme::lerp(c, Color32::BLACK, 0.2)),
        );
        let edge = 5.0;
        // An edge is caught from just outside the bar, too.
        let resp = ui
            .interact(
                bar.expand2(vec2(3.0, 0.0)).intersect(graph),
                ui.id().with(("bar", layer.as_str())),
                Sense::click_and_drag(),
            )
            .labeled_toggle(
                egui::WidgetType::Other,
                &bae_ui::a11y::context(&[layer_ctx, tr("Duration Bar")]),
                selected,
            );
        let hover_edge = resp.hover_pos().map(|p| {
            if (p.x - bar.left()).abs() <= edge {
                1
            } else if (p.x - bar.right()).abs() <= edge {
                2
            } else {
                0
            }
        });
        // AE 26 (#185): Pan Behind slips the trimmed body. Alt still moves it.
        let slip = !locked
            && (resp.hovered() || resp.drag_started())
            && source.is_some_and(|(start, end)| start < a || end > b)
            && !ui.input(|i| i.modifiers.alt)
            && crate::tools::shared(cx.resources).current() == crate::tools::Tool::PanBehind;
        if matches!(hover_edge, Some(1 | 2)) {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        } else if slip {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
        if resp.clicked() {
            select_layer(session, stage, layer, ui.input(|i| i.modifiers));
        }
        if bae_ui::clicks::double_clicked(&resp) {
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
        if resp.drag_started_by(egui::PointerButton::Primary)
            && !locked
            && let Some(p) = ui
                .input(|i| i.pointer.press_origin())
                .or(resp.interact_pointer_pos())
        {
            let edge = if (p.x - bar.left()).abs() <= edge {
                Some(1)
            } else if (p.x - bar.right()).abs() <= edge {
                Some(2)
            } else {
                hover_edge
            };
            if !selected {
                select_layer(session, stage, layer, egui::Modifiers::NONE);
            }
            let (origin, layer) = (p.x, layer.clone());
            let layers = session.lock().selected_layers.clone();
            self.drag = Some(match edge {
                Some(1) => Drag::TrimIn {
                    origin,
                    layer,
                    layers,
                },
                Some(2) => Drag::TrimOut {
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
