//! Drags that span rows: keyframes, marquee, pick whip, reorder.

use super::*;
use bae_ui::motion::{Glide, Kind};

// Created only by a user disclosure or a committed row drag. The actual row
// list changes at once, as do the hit regions in the outline and time graph.
pub(super) struct RowMotion {
    pub revision: Option<u64>,
    pub axis: TimeAxis,
    pub offset: f32,
    pub count: usize,
    pub fold: Option<(f32, Option<Glide>)>,
    layers: Vec<(PrimPath, Glide)>,
    dy: f32,
}

impl RowMotion {
    pub fn fold(y: f32, count: usize, offset: f32, axis: TimeAxis, carry: Option<Glide>) -> Self {
        Self {
            revision: None,
            axis,
            offset,
            count,
            fold: Some((y, carry)),
            layers: Vec::new(),
            dy: 0.,
        }
    }

    pub fn prepare(&mut self, ui: &Ui, count: usize) {
        if let Some((_, position)) = &mut self.fold {
            let g = position.get_or_insert_with(|| Glide::from(Pos2::ZERO));
            if self.count != count {
                g.shown.y += (self.count as f32 - count as f32) * row_height();
                self.count = count;
            }
            self.dy = g
                .advance(ui.ctx(), Pos2::ZERO, Kind::Move, ui.pixels_per_point())
                .y;
        }
    }

    pub fn position(
        &mut self,
        ui: &Ui,
        row: &Row,
        rect: Rect,
        path: &PrimPath,
    ) -> Option<(f32, Rect)> {
        let mut bounds = ui.clip_rect();
        if let Some((line, _)) = &self.fold {
            if rect.top() < *line - 0.1 {
                return None;
            }
            bounds.min.y = bounds.top().max(*line);
        } else if matches!(row.kind, RowKind::Layer) {
            self.dy = self
                .layers
                .iter_mut()
                .find(|(p, _)| p == path)
                .map_or(0., |(_, g)| {
                    g.advance(
                        ui.ctx(),
                        pos2(0., rect.top()),
                        Kind::Move,
                        ui.pixels_per_point(),
                    )
                    .y - rect.top()
                });
        }
        (self.dy != 0.).then_some((self.dy, bounds))
    }
}

/// What this frame drew where, for drags that end over it.
pub(super) struct Hits<'a> {
    pub(super) axis: TimeAxis,
    pub(super) rows: &'a [Row],
    /// Keyframes in the time graph.
    pub(super) keys: &'a [(Rect, KeyRef)],
    /// Layer duration bars.
    pub(super) bars: &'a [(Rect, PrimPath)],
    /// Layer rows.
    pub(super) layer_rows: &'a [(Rect, PrimPath)],
    /// The other rows (properties, groups …) and their layers.
    pub(super) content_rows: &'a [(Rect, PrimPath)],
    /// Property rows (an effect or a mask as a whole: empty attribute).
    pub(super) prop_rows: &'a [(Rect, PrimPath, String)],
}

/// How many rows a second go by while a layer is dragged `inside` points before an edge of the
/// list: none until it is within a row's height or so, the more the nearer it is (AE 26.2.1).
fn edge_speed(inside: f32, row_h: f32) -> f32 {
    55.0 * (1.0 - inside / (0.85 * row_h)).clamp(0.0, 1.0)
}

#[derive(Default)]
struct MarqueeHits {
    keys: Vec<(Rect, KeyRef)>,
    bars: Vec<(Rect, PrimPath)>,
}

impl MarqueeHits {
    fn in_box(
        stage: &Stage,
        rows: &[Row],
        layers: &[PrimPath],
        top: f32,
        axis: TimeAxis,
        hit: Rect,
    ) -> Self {
        let mut found = Self::default();
        let row_h = row_height();
        let first = ((hit.top() - top) / row_h).floor() as usize;
        let last = ((hit.bottom() - top) / row_h).floor() as usize;
        for (i, row) in rows.iter().enumerate().take(last + 1).skip(first) {
            let y = top + i as f32 * row_h;
            match &row.kind {
                RowKind::Prop { path, attr, .. } => {
                    let Some(spec) = query::attr_spec(stage, path, attr) else {
                        continue;
                    };
                    let timing = query::key_timing(stage, path);
                    for &t in spec.keyframes.keys() {
                        let c = pos2(axis.x(timing.comp_time(t)), y + row_h * 0.5);
                        let rect = Rect::from_center_size(c, keys::hit_size());
                        if hit.intersects(rect) {
                            found
                                .keys
                                .push((rect, KeyRef::new(path.clone(), attr.clone(), t)));
                        }
                    }
                }
                RowKind::Layer => {
                    let layer = &layers[row.layer_index];
                    let t = query::layer_timing(stage, layer);
                    let rect = layer_bar::bar_bounds(
                        axis.x(t.in_point.min(t.out_point)),
                        axis.x(t.in_point.max(t.out_point)),
                        y,
                        y + row_h,
                    );
                    if hit.intersects(rect) && rect.width() > 0. {
                        found.bars.push((rect, layer.clone()));
                    }
                }
                _ => {}
            }
        }
        found
    }
}

impl TimelinePanel {
    /// A layer dragged to the first or last row in sight brings the rows beyond it.
    fn scroll_at_edge(&mut self, ui: &Ui, rows: Rect, y: f32, count: usize) {
        let row_h = row_height();
        let up = edge_speed(y - rows.top(), row_h);
        let down = edge_speed(rows.bottom() - y, row_h);
        let dt = ui.input(|i| i.stable_dt).min(0.1);
        let by = (down - up) * row_h * dt;
        self.scroll_rows_by(ui, rows, count, by);
    }

    fn scroll_rows_by(&mut self, ui: &Ui, rows: Rect, count: usize, by: f32) {
        let row_h = row_height();
        let y = (self.rows_offset + by).clamp(0., (count as f32 * row_h - rows.height()).max(0.));
        if by != 0. && y != self.rows_offset {
            self.pan_rows = Some(y);
            ui.ctx().request_repaint();
        }
    }

    fn scroll_marquee(
        &mut self,
        ui: &Ui,
        body: Rect,
        p: Pos2,
        axis: TimeAxis,
        duration: Time,
        count: usize,
    ) {
        let dt = ui.input(|i| i.stable_dt).min(0.1);
        // Keep accelerating a few rows past the edge. Bound the step even
        // if the pointer leaves the window or the previous frame was slow.
        let row_h = row_height();
        let speed = |d: f32, unit| edge_speed(d, unit) * (1. + (-d / (3. * unit)).clamp(0., 2.));
        // The time axis does not scale with the height of a layer.
        let dx = (speed(body.right() - p.x, ROW_H) - speed(p.x - body.left(), ROW_H)) * ROW_H * dt;
        let dy = (speed(body.bottom() - p.y, row_h) - speed(p.y - body.top(), row_h)) * row_h * dt;
        let end = (duration - axis.span).max(Time::ZERO);
        let x = (axis.start + Time((f64::from(dx) * axis.per_point()).round() as i64))
            .clamp(Time::ZERO, end);
        if dx != 0. && x != axis.start {
            self.scroll = x;
            ui.ctx().request_repaint();
        }
        self.scroll_rows_by(ui, body, count, dy);
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn finish_drags(
        &mut self,
        ui: &Ui,
        cx: &mut PanelContext<'_>,
        session: &SharedSession,
        info: &CompInfo,
        graph_body: Rect,
        hits: Hits<'_>,
        comp_layers: &[PrimPath],
    ) {
        let Hits {
            axis,
            rows,
            keys: key_rects,
            bars,
            layer_rows,
            content_rows,
            prop_rows,
        } = hits;
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let released = ui.input(|i| i.pointer.primary_released());
        if !released
            && let Some(
                Drag::MatteWhip { origin, .. }
                | Drag::PickWhip { origin, .. }
                | Drag::ExprWhip { origin, .. },
            ) = &self.drag
        {
            bae_ui::dock::gesture::guide(
                ui.ctx(),
                *origin,
                pointer,
                Stroke::new(1.5, color::ACCENT),
            );
        }
        // A marquee box may cross from the outline into the time graph and
        // back (AE draws it over both).
        let rows_area =
            Rect::from_min_max(pos2(ui.max_rect().left(), graph_body.top()), graph_body.max);
        match self.drag.clone() {
            Some(Drag::Keys { .. }) => {
                let plan = self.key_plan.clone();
                if let Some(x) = plan.as_ref().and_then(|p| p.snap_x) {
                    ui.painter().with_clip_rect(graph_body).vline(
                        x,
                        graph_body.y_range(),
                        Stroke::new(1.0, keys::SNAP),
                    );
                }
                if released {
                    self.drag = None;
                    if let Some(plan) = plan {
                        self.commit_key_drag(cx, session, &plan);
                    }
                }
            }
            Some(
                drag @ (Drag::Move { .. }
                | Drag::TimeCell { .. }
                | Drag::TrimIn { .. }
                | Drag::TrimOut { .. }
                | Drag::Slip { .. }),
            ) => {
                if let Some(x) = self.bar_plan.and_then(|p| p.snap_x) {
                    ui.painter().with_clip_rect(graph_body).vline(
                        x,
                        graph_body.y_range(),
                        Stroke::new(1.0, keys::SNAP),
                    );
                }
                if released {
                    self.drag = None;
                    if let Some(plan) = self.bar_plan {
                        self.commit_bar_drag(cx, session, info, &drag, plan);
                    }
                }
            }
            Some(Drag::Marker { .. }) => {
                if released {
                    self.drag = None;
                    if let Some(plan) = self.marker_plan.clone() {
                        self.commit_marker_drag(cx, &plan);
                    }
                }
            }
            Some(Drag::Marquee {
                time,
                row_y,
                mode,
                base,
            }) => {
                if let Some(p) = pointer {
                    let top = graph_body.top() - self.rows_offset;
                    let origin = pos2(axis.x(time), top + row_y);
                    let r = Rect::from_two_pos(origin, p);
                    if !released {
                        self.scroll_marquee(ui, graph_body, p, axis, info.duration, rows.len());
                        let shown = r.intersect(rows_area);
                        paint_marquee(ui, shown);
                        #[cfg(test)]
                        {
                            self.last_marquee = Some(shown);
                        }
                    }
                    let stage = cx.stage;
                    // The initial corner stays at its original time and row. When it
                    // leaves the viewport, include rows no longer drawn by show_rows.
                    let hit = Rect::from_two_pos(origin, graph_body.clamp(p));
                    let offscreen;
                    let (key_rects, bars) = if graph_body.contains(origin) {
                        (key_rects, bars)
                    } else {
                        offscreen = MarqueeHits::in_box(stage, rows, comp_layers, top, axis, hit);
                        (offscreen.keys.as_slice(), offscreen.bars.as_slice())
                    };
                    // Keyframes of a locked layer cannot be selected (AE).
                    let mut keys: Vec<KeyRef> = Vec::new();
                    let mut found: HashSet<&KeyRef> = HashSet::new();
                    for (kr, k) in key_rects {
                        if hit.intersects(*kr)
                            && query::locked_layer_of(stage, &k.path).is_none()
                            && found.insert(k)
                        {
                            keys.push(k.clone());
                        }
                    }
                    // Without keyframes, the layers whose bars it touches, as
                    // clicking a bar would select them (not locked ones).
                    let mut layers: Vec<PrimPath> = Vec::new();
                    if keys.is_empty() {
                        for (bar, l) in bars {
                            if hit.intersects(*bar)
                                && !query::is_locked(stage, l)
                                && !layers.contains(l)
                            {
                                layers.push(l.clone());
                            }
                        }
                    }
                    let mut s = session.lock();
                    let before = MarqueeBase::of(&s);
                    base.apply_graph(&mut s, stage, mode, keys, layers);
                    // The rows were drawn already: show the change next frame.
                    if MarqueeBase::of(&s) != before {
                        ui.ctx().request_repaint();
                    }
                }
                if released {
                    self.drag = None;
                }
            }
            Some(Drag::LayerMarquee { origin, mode, base }) => {
                let origin = origin - vec2(0., self.rows_offset);
                // (Held for long without moving there is no box: the row under
                // the pointer is not selected.)
                if let Some(p) = pointer.filter(|p| p.distance(origin) > 3.0) {
                    let r = Rect::from_two_pos(origin, p);
                    if !released {
                        self.scroll_at_edge(ui, rows_area, p.y, rows.len());
                        let shown = r.intersect(rows_area);
                        paint_marquee(ui, shown);
                        #[cfg(test)]
                        {
                            self.last_marquee = Some(shown);
                        }
                    }
                    // Keep the first corner in content coordinates. Virtualized rows
                    // already scrolled past still belong to this selection.
                    let top = rows_area.top() - self.rows_offset;
                    let hit = Rect::from_two_pos(origin, rows_area.clamp(p));
                    let row_h = row_height();
                    let first = ((hit.top() - top) / row_h).floor() as usize;
                    let last = ((hit.bottom() - top) / row_h).floor() as usize;
                    let stage = cx.stage;
                    let (mut layers, mut owners) = (Vec::new(), Vec::new());
                    let (mut props, mut groups) = (Vec::new(), Vec::new());
                    for row in rows.iter().take(last + 1).skip(first) {
                        let layer = &comp_layers[row.layer_index];
                        if matches!(row.kind, RowKind::Expression { .. })
                            || query::is_locked(stage, layer)
                        {
                            continue;
                        }
                        if matches!(row.kind, RowKind::Layer) {
                            layers.push(layer.clone());
                            continue;
                        }
                        // A covered layer follows the marquee mode. Only a layer
                        // whose children alone are covered is selected unconditionally.
                        if layers.last() != Some(layer) && owners.last() != Some(layer) {
                            owners.push(layer.clone());
                        }
                        match &row.kind {
                            RowKind::Prop { path, attr, .. }
                                if !attr.is_empty()
                                    && query::locked_layer_of(stage, path).is_none() =>
                            {
                                props.push((path.clone(), attr.clone()))
                            }
                            RowKind::Group { id, .. }
                                if !crate::session::group_prim(id)
                                    .is_some_and(|p| crate::masks::locked(stage, &p)) =>
                            {
                                groups.push(id.clone())
                            }
                            _ => {}
                        }
                    }
                    let mut s = session.lock();
                    let before = MarqueeBase::of(&s);
                    base.apply_outline(&mut s, stage, mode, layers, owners, props, groups);
                    if MarqueeBase::of(&s) != before {
                        ui.ctx().request_repaint();
                    }
                }
                if released {
                    self.drag = None;
                }
            }
            Some(Drag::MatteWhip { layer, targets, .. }) => {
                if released {
                    self.drag = None;
                    if let Some(p) = pointer
                        && let Some((_, target)) = layer_rows.iter().find(|(r, _)| r.contains(p))
                        && *target != layer
                    {
                        modes::edit_mattes(cx, &targets, modes::MatteEdit::Source(Some(target)));
                    }
                }
            }
            Some(Drag::PickWhip {
                layer, mut layers, ..
            }) => {
                let target = pointer.and_then(|p| {
                    layer_rows
                        .iter()
                        .find(|(r, t)| r.contains(p) && t != &layer)
                });
                if released {
                    self.drag = None;
                    if let Some((_, target)) = target {
                        layers.retain(|p| p != target);
                        let now = session.lock().time(&info.path);
                        let mods = super::rows::parent_modifiers(ui);
                        cx.invoke_with(
                            "layer.set_parent",
                            super::rows::parent_params(&layers, Some(target), now, mods),
                        );
                    }
                } else if let Some(p) = pointer {
                    parent_hint(ui, p, target.map(|(r, _)| *r));
                }
            }
            Some(Drag::ExprWhip { whip, .. }) => {
                if released {
                    self.drag = None;
                    let now = session.lock().time(&info.path);
                    let eval = self.eval.get(cx.stage);
                    if let Some(p) = pointer {
                        if let Some((_, path, attr)) =
                            prop_rows.iter().find(|(r, ..)| r.contains(p))
                        {
                            let attr = (!attr.is_empty()).then_some(attr.as_str());
                            crate::expr::link(cx, eval, &whip, path, attr, now);
                        } else if let Some((_, layer)) =
                            layer_rows.iter().find(|(r, _)| r.contains(p))
                        {
                            crate::expr::link(cx, eval, &whip, layer, None, now);
                        }
                    }
                }
            }
            // Over the Essential Graphics list, their media is published there.
            Some(Drag::Reorder { layers })
                if crate::essential_graphics::takes_layers(ui.ctx(), cx.stage, &layers) =>
            {
                if released {
                    self.drag = None;
                    crate::essential_graphics::publish_media(cx, session, &layers);
                }
            }
            Some(Drag::Reorder { layers }) => {
                // Outside of the list it goes nowhere, and nothing scrolls (AE 26.2.1).
                if let Some(p) = pointer.filter(|p| rows_area.y_range().contains(p.y)) {
                    let target = layer_rows
                        .iter()
                        .position(|(r, _)| p.y < r.center().y)
                        .unwrap_or(layer_rows.len());
                    let y = layer_rows.get(target).map_or_else(
                        || {
                            layer_rows
                                .last()
                                .map_or(graph_body.top(), |(r, _)| r.bottom())
                        },
                        |(r, _)| r.top(),
                    );
                    ui.painter().hline(
                        graph_body.left() - 400.0..=graph_body.right(),
                        y,
                        Stroke::new(2.0, color::ACCENT),
                    );
                    if !released {
                        self.scroll_at_edge(ui, rows_area, p.y, rows.len());
                    } else {
                        self.drag = None;
                        // How many of the comp's layers are above the place: only those in
                        // sight have rows, and there may be more below the last one, which
                        // may be a property's.
                        let number = |l: &PrimPath| comp_layers.iter().position(|x| x == l);
                        let above = match layer_rows.get(target) {
                            Some((_, next)) => number(next),
                            None => (layer_rows.iter().chain(content_rows))
                                .max_by(|(a, _), (b, _)| a.top().total_cmp(&b.top()))
                                .and_then(|(_, l)| Some(number(l)? + 1)),
                        }
                        .unwrap_or(comp_layers.len());
                        // Its index among them without the moved ones.
                        let index = comp_layers[..above]
                            .iter()
                            .filter(|l| !layers.contains(l))
                            .count();
                        let mut current: Vec<usize> = layers.iter().filter_map(number).collect();
                        current.sort_unstable();
                        if !current.iter().copied().eq(index..index + current.len()) {
                            if bae_ui::motion::enabled(ui.ctx()) {
                                let stay = layer_rows
                                    .iter()
                                    .filter(|(_, path)| !layers.contains(path))
                                    .map(|(r, p)| (p.clone(), Glide::from(pos2(0., r.top()))))
                                    .collect();
                                self.reflow = Some(Box::new(RowMotion {
                                    revision: None,
                                    axis,
                                    offset: self.rows_offset,
                                    count: rows.len(),
                                    fold: None,
                                    layers: stay,
                                    dy: 0.,
                                }));
                            }
                            cx.invoke_with(
                                "layer.reorder",
                                json!({"layers": layers, "index": index}),
                            );
                        }
                    }
                } else if released {
                    self.drag = None;
                }
            }
            // Bar and work-area drags finish in their own widgets; if the row
            // scrolled out of view, drop the drag instead of leaving it stuck.
            Some(Drag::Cti | Drag::WorkArea { .. } | Drag::MarkerFromBin) if released => {
                self.drag = None
            }
            _ => {}
        }
    }
}

/// The marquee box. Not on the release frame: nothing would repaint the
/// panel to take it away.
fn paint_marquee(ui: &Ui, r: Rect) {
    ui.painter().rect(
        r,
        0.0,
        Color32::from_rgba_unmultiplied(0x40, 0x96, 0xf3, 30),
        Stroke::new(1.0, color::ACCENT),
        egui::StrokeKind::Inside,
    );
}

/// Keep the target and modifier help above the scrolling rows and the time graph.
fn parent_hint(ui: &Ui, p: Pos2, target: Option<Rect>) {
    let paint = ui.ctx().debug_painter();
    if let Some(row) = target {
        paint.rect_stroke(
            row.shrink(1.),
            0.,
            Stroke::new(1., color::ACCENT),
            egui::StrokeKind::Inside,
        );
    }
    let text = if cfg!(target_os = "macos") {
        tr("Shift to move to parent · Option to jump · Cmd-click to unparent")
    } else {
        tr("Shift to move to parent · Alt to jump · Ctrl-click to unparent")
    };
    let screen = ui.ctx().content_rect();
    let label = paint.layout(
        text.to_owned(),
        theme::font(12.),
        color::TEXT_STRONG,
        (screen.width() - 12.).max(1.),
    );
    let size = label.size() + vec2(12., 6.);
    let y = if p.y + size.y + 18. > screen.bottom() {
        p.y - size.y - 8.
    } else {
        p.y + 18.
    };
    let at = pos2(
        (p.x + 8.).min(screen.right() - size.x).max(screen.left()),
        y.max(screen.top()),
    );
    paint.rect_filled(Rect::from_min_size(at, size), 3., color::APP_BG);
    paint.galley(at + vec2(6., 3.), label, color::TEXT_STRONG);
}
