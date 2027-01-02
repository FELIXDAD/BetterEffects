//! Header, tool shelf, navigation and the orange selection wire drawn over
//! the composition viewer. Widgets sit on the edges so the center still orbits.

use super::{scene, text, theme, widgets};
use crate::{Tool, common, tools};
use bae_anim::glam::DVec3;
use bae_model::{LayerKind, PrimPath};
use bae_motion::query;
use bae_ui::PanelContext;
use egui::{Align, Color32, FontId, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};

pub fn overlay(ui: &mut Ui, cx: &mut PanelContext<'_>, rect: Rect) {
    if rect.width() < 80.0 || rect.height() < 80.0 {
        return;
    }
    let header = Rect::from_min_size(rect.min, vec2(rect.width(), theme::HEADER));
    let body = Rect::from_min_max(pos2(rect.left(), header.bottom()), rect.max);
    widgets::fill(ui, header, theme::HEADER_BG);
    header_row(ui, cx, header);
    tool_settings(ui, cx, body);
    let shelf = Rect::from_min_size(
        pos2(body.left(), body.top() + 28.0),
        vec2(theme::TOOL_W, (body.height() - 28.0).max(0.0)),
    );
    tool_shelf(ui, cx, shelf);
    nav(ui, cx, body);
    caption(ui, cx, body);
    add_popup(ui, cx, pos2(rect.left() + 160.0, header.bottom()));
}

fn button_width(ui: &Ui, label: &str) -> f32 {
    ui.painter()
        .layout_no_wrap(
            label.to_owned(),
            FontId::proportional(theme::FONT),
            theme::TEXT,
        )
        .size()
        .x
        + 12.0
}

fn header_row(ui: &mut Ui, cx: &mut PanelContext<'_>, rect: Rect) {
    // English labels are wider than the Chinese ones. Measure this row and
    // keep the transform menus in their own lane so they cannot paint across
    // Object. A nested layout here used to claim the whole lane and shove
    // Global leftward onto that menu.
    let gap = 2.0;
    let shade_w = 18.0 * 4.0 + gap * 3.0;
    let mut right_w = shade_w + 12.0;
    for name in [
        "Perspective",
        "Overlays",
        "Proportional Editing",
        "Snap",
        "Median Point",
        "Global",
    ] {
        right_w += button_width(ui, &text(name)) + gap;
    }
    let right_w = right_w.min((rect.width() - 8.0).max(0.0));
    let left = Rect::from_min_max(
        rect.min,
        pos2((rect.right() - right_w).max(rect.left()), rect.bottom()),
    );
    let right = Rect::from_min_max(pos2(left.right(), rect.top()), rect.max);
    let mut row = ui.new_child(
        UiBuilder::new()
            .max_rect(left.shrink2(vec2(4.0, 0.0)))
            .layout(egui::Layout::left_to_right(Align::Center)),
    );
    row.set_clip_rect(left);
    row.spacing_mut().item_spacing.x = 2.0;
    if widgets::header_button(&mut row, &text("3D Viewport")).clicked() {
        widgets::unfinished(cx);
    }
    let edit = ui.ctx().data(|d| {
        d.get_temp::<bool>(egui::Id::new("blend.mesh"))
            .unwrap_or_default()
    });
    if widgets::header_button(
        &mut row,
        &text(if edit { "Edit Mode" } else { "Object mode" }),
    )
    .clicked()
    {
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::new("blend.mode_toggle"), true));
        ui.ctx().request_repaint();
    }
    let _menu = widgets::flat_menu(&mut row, &text("View"), |ui| {
        let id = egui::Id::new("blend.orbit_selection");
        let mut around = ui
            .ctx()
            .data(|d| d.get_temp::<bool>(id).unwrap_or_default());
        let response = ui.checkbox(&mut around, text("Orbit Around Selection"));
        #[cfg(feature = "preview-tour")]
        ui.ctx().data_mut(|d| {
            d.insert_temp(egui::Id::new("blend.orbitToggle"), response.rect.center())
        });
        if response.changed() {
            ui.ctx().data_mut(|d| d.insert_temp(id, around));
        }
    });
    #[cfg(feature = "preview-tour")]
    ui.ctx()
        .data_mut(|d| d.insert_temp(egui::Id::new("blend.viewMenu"), _menu.rect.center()));
    if widgets::header_button(&mut row, &text("Select")).clicked() {
        widgets::unfinished(cx);
    }
    widgets::flat_menu(&mut row, &text("Add Object"), |ui| {
        for (name, shape) in [("Cube", "cube"), ("Sphere", "sphere"), ("Plane", "plane")] {
            if ui.button(text(name)).clicked() {
                add_mesh(cx, shape);
                ui.close();
            }
        }
        if ui.button(text("Light object")).clicked() {
            add_kind(cx, LayerKind::Light);
            ui.close();
        }
        if ui.button(text("Camera")).clicked() {
            add_kind(cx, LayerKind::Camera);
            ui.close();
        }
    });
    if widgets::header_button(&mut row, &text("Object")).clicked() {
        widgets::unfinished(cx);
    }
    let mut end = ui.new_child(
        UiBuilder::new()
            .max_rect(right.shrink2(vec2(4.0, 0.0)))
            .layout(egui::Layout::right_to_left(Align::Center)),
    );
    end.set_clip_rect(right);
    end.spacing_mut().item_spacing.x = 2.0;
    shading(&mut end, cx);
    if widgets::header_button(&mut end, &text("Perspective")).clicked() {
        widgets::unfinished(cx);
    }
    if widgets::header_button(&mut end, &text("Overlays")).clicked() {
        widgets::unfinished(cx);
    }
    for name in ["Proportional Editing", "Snap", "Median Point", "Global"] {
        if widgets::header_button(&mut end, &text(name)).clicked() {
            widgets::unfinished(cx);
        }
    }
}

fn add_popup(ui: &Ui, cx: &mut PanelContext<'_>, origin: egui::Pos2) {
    let open = ui.ctx().data(|d| {
        d.get_temp::<bool>(egui::Id::new("blend.add"))
            .unwrap_or(false)
    });
    if !open {
        return;
    }
    let mut close = ui.input(|i| i.key_pressed(egui::Key::Escape));
    egui::Area::new(egui::Id::new("blend.add.menu"))
        .order(egui::Order::Foreground)
        .fixed_pos(origin)
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                for (name, shape) in [("Cube", "cube"), ("Sphere", "sphere"), ("Plane", "plane")] {
                    if ui.button(text(name)).clicked() {
                        add_mesh(cx, shape);
                        close = true;
                    }
                }
                if ui.button(text("Light object")).clicked() {
                    add_kind(cx, LayerKind::Light);
                    close = true;
                }
                if ui.button(text("Camera")).clicked() {
                    add_kind(cx, LayerKind::Camera);
                    close = true;
                }
            });
        });
    if close {
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::new("blend.add"), false));
    }
}

fn shading(ui: &mut Ui, cx: &mut PanelContext<'_>) {
    let active = common::session(cx.resources).lock().active_comp.clone();
    let rendered = active.as_ref().is_some_and(|p| {
        bae_render::cycles::enabled(cx.stage, p) && bae_render::cycles::program().is_some()
    });
    let colors = [
        Color32::from_rgb(200, 200, 200),
        Color32::from_rgb(170, 170, 170),
        Color32::from_rgb(190, 120, 90),
        Color32::from_rgb(230, 180, 120),
    ];
    // Right-to-left parent. An inner left-to-right layout would take the whole
    // remaining lane and park these circles on its left edge, pushing Global
    // into Object. Take only the four buttons, then draw them left to right.
    let gap = 2.0;
    let width = 18.0 * colors.len() as f32 + gap * (colors.len() - 1) as f32;
    let (band, _) = ui.allocate_exact_size(vec2(width, theme::HEADER), Sense::hover());
    for (i, color) in colors.into_iter().enumerate() {
        let rect = Rect::from_min_size(
            pos2(band.left() + i as f32 * (18.0 + gap), band.top()),
            vec2(18.0, band.height()),
        );
        let resp = ui.interact(rect, ui.id().with(("shade", i)), Sense::click());
        let p = ui.painter();
        let mid = rect.center();
        if i == if rendered { 3 } else { 1 } {
            p.rect_filled(
                rect.shrink2(vec2(0., 2.)),
                3.,
                Color32::from_rgb(55, 101, 149),
            );
        }
        if i == 0 {
            p.circle_stroke(mid, 6.0, Stroke::new(1.2, color));
        } else {
            p.circle_filled(mid, 6.0, color);
            p.circle_stroke(mid, 6.0, Stroke::new(1.0, theme::TOP));
        }
        if i == 3 {
            super::note_region(ui.ctx(), "cycles", rect);
            resp.clone().on_hover_text(text("Rendered · Cycles"));
        }
        if resp.clicked() {
            if i == 1 || i == 3 {
                super::cycles::select(ui, cx, i == 3);
            } else {
                widgets::unfinished(cx);
            }
        }
    }
}

/// Select, cursor, transform, annotate, and add cube. Each control is its own
/// rounded square on the viewport, with a gap between groups.
fn tool_shelf(ui: &mut Ui, cx: &mut PanelContext<'_>, rect: Rect) {
    let current = scene::shelf(ui.ctx());
    let icons = [
        Some(bae_ui::icons::Icon::Selection),
        Some(bae_ui::icons::Icon::EffectPoint),
        None,
        Some(bae_ui::icons::Icon::Rotate),
        Some(bae_ui::icons::Icon::Resize),
        None,
        Some(bae_ui::icons::Icon::Pen),
        Some(bae_ui::icons::Icon::Measure),
        Some(bae_ui::icons::Icon::Cube),
    ];
    let mut y = rect.top() + 6.0;
    for (i, icon) in icons.into_iter().enumerate() {
        if i == 2 || i == 6 || i == 8 {
            y += 8.0;
        }
        let r = Rect::from_min_size(pos2(rect.left() + 7.0, y), vec2(26.0, 26.0));
        let resp = ui.interact(r, ui.id().with(("shelf", i)), Sense::click());
        let bg = if current == i as u8 {
            theme::BLUE
        } else if resp.hovered() {
            Color32::from_rgb(70, 70, 70)
        } else {
            Color32::from_rgb(50, 50, 50)
        };
        ui.painter().rect_filled(r, 6.0, bg);
        let glyph = Rect::from_center_size(r.center(), vec2(16.0, 16.0));
        if let Some(icon) = icon {
            bae_ui::icons::paint(ui.painter(), glyph, icon, theme::TEXT);
        } else if i == 2 {
            axis_cross(ui, r, false);
        } else {
            axis_cross(ui, r, true);
        }
        if resp.clicked() {
            scene::set_shelf(ui.ctx(), i as u8);
            match i {
                0 => set_gizmo(cx, None),
                1 | 6 | 7 => widgets::unfinished(cx),
                2 => set_gizmo(cx, Some(tools::GizmoMode::Position)),
                3 => set_gizmo(cx, Some(tools::GizmoMode::Rotation)),
                4 => set_gizmo(cx, Some(tools::GizmoMode::Scale)),
                5 => set_gizmo(cx, Some(tools::GizmoMode::Universal)),
                _ => add_mesh(cx, "cube"),
            }
        }
        y += 28.0;
    }
}

/// Second header row: selection modes on the left, Options on the right.
fn tool_settings(ui: &mut Ui, cx: &mut PanelContext<'_>, body: Rect) {
    let y = body.top() + 4.0;
    let mut x = body.left() + theme::TOOL_W + 6.0;
    for i in 0..4 {
        let r = Rect::from_min_size(pos2(x, y), vec2(22.0, 20.0));
        let resp = ui.interact(r, ui.id().with(("select-mode", i)), Sense::click());
        let bg = if i == 0 {
            theme::BLUE
        } else if resp.hovered() {
            Color32::from_rgb(70, 70, 70)
        } else {
            Color32::from_rgb(50, 50, 50)
        };
        ui.painter().rect_filled(r, 4.0, bg);
        let inner = r.shrink(3.0);
        let color = theme::TEXT;
        let p = ui.painter();
        match i {
            0 => {
                p.rect_stroke(
                    inner,
                    1.0,
                    Stroke::new(1.1, color),
                    egui::StrokeKind::Inside,
                );
            }
            1 => {
                p.circle_stroke(inner.center(), 5.0, Stroke::new(1.1, color));
            }
            2 => {
                let tip = pos2(inner.right(), inner.center().y);
                p.line_segment([inner.left_top(), tip], Stroke::new(1.1, color));
                p.line_segment([tip, inner.left_bottom()], Stroke::new(1.1, color));
            }
            _ => {
                p.circle_filled(inner.center(), 2.0, color);
            }
        }
        if resp.clicked() {
            widgets::unfinished(cx);
        }
        x += 24.0;
    }
    let opt = Rect::from_min_size(pos2(body.right() - 86.0, y), vec2(78.0, 22.0));
    let mut row = ui.new_child(
        UiBuilder::new()
            .max_rect(opt)
            .layout(egui::Layout::left_to_right(Align::Center)),
    );
    if widgets::dropdown(&mut row, &text("Options")).clicked() {
        widgets::unfinished(cx);
    }
}

fn set_gizmo(cx: &PanelContext<'_>, mode: Option<tools::GizmoMode>) {
    let tools = tools::shared(cx.resources);
    let mut tools = tools.lock();
    tools.set(Tool::Selection);
    if let Some(mode) = mode {
        tools.options.gizmo = mode;
    }
}

fn add_mesh(cx: &mut PanelContext<'_>, shape: &str) {
    let session = common::session(cx.resources);
    tools::shared(cx.resources).lock().set(Tool::Selection);
    crate::actions::new_mesh(cx, &session, shape);
}

fn add_kind(cx: &mut PanelContext<'_>, kind: LayerKind) {
    let session = common::session(cx.resources);
    common::new_layer(cx, &session, kind, serde_json::json!({}));
}

fn axis_cross(ui: &Ui, r: Rect, with_z: bool) {
    let p = ui.painter();
    let c = r.center();
    p.line_segment([c, c + vec2(9.0, 0.0)], Stroke::new(1.6, theme::AXIS_X));
    p.line_segment([c, c + vec2(0.0, -9.0)], Stroke::new(1.6, theme::AXIS_Y));
    if with_z {
        p.line_segment([c, c + vec2(-6.0, 6.0)], Stroke::new(1.6, theme::AXIS_Z));
    }
}

fn nav(ui: &Ui, cx: &mut PanelContext<'_>, body: Rect) {
    use bae_render::camera::OrthoView;
    let axes = ui.ctx().data(|d| {
        d.get_temp::<[(f32, f32); 3]>(egui::Id::new("blend.nav_axes"))
            .unwrap_or([(0.7, 0.4), (-0.6, 0.5), (0.05, -0.9)])
    });
    let c = pos2(body.right() - 52.0, body.top() + 86.0);
    let p = ui.painter();
    p.circle_stroke(c, 22.0, Stroke::new(1.0, Color32::from_white_alpha(40)));
    let arm = 26.0;
    let dots = [
        (theme::AXIS_X, "X", OrthoView::Right, OrthoView::Left),
        (theme::AXIS_Y, "Y", OrthoView::Back, OrthoView::Front),
        (theme::AXIS_Z, "Z", OrthoView::Top, OrthoView::Bottom),
    ];
    let ball = Rect::from_center_size(c, vec2(68., 68.));
    let response = ui.interact(ball, ui.id().with("nav-ball"), Sense::click_and_drag());
    ui.ctx()
        .data_mut(|d| d.insert_temp(egui::Id::new("blend.ball"), c));
    let click = response
        .interact_pointer_pos()
        .filter(|_| response.clicked());
    let mut closest = 9.;
    let mut picked = None;
    for (i, (color, letter, positive, negative)) in dots.into_iter().enumerate() {
        let dir = vec2(axes[i].0, axes[i].1);
        let end = c + dir * arm;
        p.line_segment([c, end], Stroke::new(1.6, color));
        p.circle_filled(end, 7.0, color);
        p.text(
            end,
            egui::Align2::CENTER_CENTER,
            letter,
            FontId::proportional(9.0),
            Color32::from_rgb(20, 20, 20),
        );
        // Negative axes are hollow rings, with no stem.
        let neg = c - dir * arm;
        p.circle_stroke(neg, 5.5, Stroke::new(1.5, color.gamma_multiply(0.75)));
        if let Some(pos) = click {
            for (point, axis) in [(end, positive), (neg, negative)] {
                let distance = point.distance(pos);
                if distance < closest {
                    closest = distance;
                    picked = Some(axis);
                }
            }
        }
    }
    if let Some(axis) = picked {
        super::navigation::click_axis(ui.ctx(), axis);
    }
    let mut y = c.y + arm + 16.0;
    for i in 0..4 {
        let r = Rect::from_center_size(pos2(body.right() - 32.0, y + 11.0), vec2(22.0, 22.0));
        let resp = ui.interact(r, ui.id().with(("nav", i)), Sense::click());
        p.circle_filled(
            r.center(),
            10.0,
            if resp.hovered() {
                Color32::from_rgb(70, 70, 70)
            } else {
                Color32::from_rgb(48, 48, 48)
            },
        );
        p.circle_stroke(
            r.center(),
            10.0,
            Stroke::new(1.0, Color32::from_white_alpha(30)),
        );
        nav_glyph(ui, r.center(), i);
        if resp.clicked() {
            use super::{input::Action, navigation::enqueue};
            match i {
                2 => enqueue(ui.ctx(), Action::Camera),
                3 => enqueue(ui.ctx(), Action::Projection),
                _ => widgets::unfinished(cx),
            }
        }
        y += 26.0;
    }
}

fn nav_glyph(ui: &Ui, c: egui::Pos2, kind: usize) {
    let p = ui.painter();
    let color = theme::TEXT;
    match kind {
        0 => {
            p.circle_stroke(c + vec2(-1.0, -1.0), 3.2, Stroke::new(1.2, color));
            p.line_segment(
                [c + vec2(1.4, 1.4), c + vec2(4.2, 4.2)],
                Stroke::new(1.3, color),
            );
        }
        1 => {
            p.line_segment(
                [c + vec2(-4.5, 0.0), c + vec2(4.5, 0.0)],
                Stroke::new(1.2, color),
            );
            p.line_segment(
                [c + vec2(0.0, -4.5), c + vec2(0.0, 4.5)],
                Stroke::new(1.2, color),
            );
        }
        2 => {
            p.line_segment(
                [c + vec2(-4.0, 2.0), c + vec2(4.0, 2.0)],
                Stroke::new(1.1, color),
            );
            p.line_segment(
                [c + vec2(-3.0, 2.0), c + vec2(-1.5, -2.5)],
                Stroke::new(1.1, color),
            );
            p.line_segment(
                [c + vec2(3.0, 2.0), c + vec2(1.5, -2.5)],
                Stroke::new(1.1, color),
            );
            p.line_segment(
                [c + vec2(-1.5, -2.5), c + vec2(1.5, -2.5)],
                Stroke::new(1.1, color),
            );
        }
        _ => {
            p.rect_stroke(
                Rect::from_center_size(c, vec2(8.0, 8.0)),
                1.0,
                Stroke::new(1.1, color),
                egui::StrokeKind::Inside,
            );
        }
    }
}

fn caption(ui: &Ui, cx: &PanelContext<'_>, body: Rect) {
    let session = common::session(cx.resources);
    let name = session
        .lock()
        .selected_layers
        .first()
        .map(|l| scene::object_label(&query::display_name_of(cx.stage, l)))
        .unwrap_or_default();
    let text = if name.is_empty() {
        format!(
            "{}    {}",
            text(super::navigation::caption(ui.ctx())),
            text("Scene Collection")
        )
    } else {
        format!(
            "{}    {} | {name}",
            text(super::navigation::caption(ui.ctx())),
            text("Scene Collection")
        )
    };
    ui.painter().text(
        pos2(body.left() + theme::TOOL_W + 10.0, body.top() + 32.0),
        egui::Align2::LEFT_TOP,
        text,
        FontId::proportional(11.0),
        theme::TEXT,
    );
}

/// Faces of a cube, outward, as corner bits (x, y, z).
const FACES: [([usize; 4], [f64; 3]); 6] = [
    ([1, 3, 7, 5], [1.0, 0.0, 0.0]),
    ([0, 4, 6, 2], [-1.0, 0.0, 0.0]),
    ([2, 3, 7, 6], [0.0, 1.0, 0.0]),
    ([0, 1, 5, 4], [0.0, -1.0, 0.0]),
    ([4, 5, 7, 6], [0.0, 0.0, 1.0]),
    ([0, 2, 3, 1], [0.0, 0.0, -1.0]),
];

pub fn outline(
    painter: &egui::Painter,
    view: &crate::render::View,
    layers: &[bae_anim::EvaluatedLayer],
    selected: &[PrimPath],
    solid: bool,
) {
    store_nav_axes(painter.ctx(), view);
    for layer in layers {
        match layer.kind {
            LayerKind::Mesh => shade_mesh(painter, view, layer, selected, solid),
            LayerKind::Camera => draw_camera(painter, view, layer),
            LayerKind::Light => draw_light(painter, view, layer),
            _ => {}
        }
    }
    draw_origin(painter, view);
}

/// Opaque lit faces, then the outer silhouette only. The fill sits on top of
/// the floor grid, so the grid does not show through the solid.
fn shade_mesh(
    painter: &egui::Painter,
    view: &crate::render::View,
    layer: &bae_anim::EvaluatedLayer,
    selected: &[PrimPath],
    solid: bool,
) {
    let (hx, hy, hz) = layer.mesh.as_ref().map_or((100.0, 100.0, 100.0), |m| {
        (m.width / 2.0, m.height / 2.0, m.depth / 2.0)
    });
    let mut corners = [None; 8];
    let mut world = [DVec3::ZERO; 8];
    for i in 0..8 {
        let local = DVec3::new(
            if i & 1 == 0 { -hx } else { hx },
            if i & 2 == 0 { -hy } else { hy },
            if i & 4 == 0 { -hz } else { hz },
        );
        world[i] = layer.world_matrix.transform_point3(local);
        corners[i] = view.project(world[i], true).filter(|p| p.is_finite());
    }
    let projected: Vec<egui::Pos2> = corners.iter().copied().flatten().collect();
    let hull = convex_hull(&projected);
    if solid && hull.len() >= 3 {
        painter.add(egui::Shape::convex_polygon(
            hull.clone(),
            Color32::from_rgb(150, 150, 150),
            Stroke::NONE,
        ));
    }
    let eye = view
        .camera
        .map(|(camera, _)| camera.position())
        .unwrap_or(DVec3::new(0.0, 0.0, -1.0));
    let centre = world.iter().copied().sum::<DVec3>() / 8.0;
    let to_eye = (eye - centre).normalize_or_zero();
    let light = DVec3::new(0.35, -0.85, -0.4).normalize_or_zero();
    for (idx, normal) in FACES {
        let n = layer
            .world_matrix
            .transform_vector3(DVec3::from_array(normal))
            .normalize_or_zero();
        if n.dot(to_eye) <= 0.02 {
            continue;
        }
        let face: Vec<egui::Pos2> = idx.iter().filter_map(|&i| corners[i]).collect();
        if !solid || face.len() < 3 {
            continue;
        }
        let lit = 0.38 + 0.62 * n.dot(light).clamp(0.0, 1.0);
        let g = (96.0 + lit * 112.0).round() as u8;
        painter.add(egui::Shape::convex_polygon(
            face,
            Color32::from_rgb(g, g, g),
            Stroke::NONE,
        ));
    }
    if hull.len() >= 3 && selected.iter().any(|p| p == &layer.path) {
        painter.add(egui::Shape::closed_line(
            hull,
            Stroke::new(2.0, theme::ORANGE),
        ));
    }
}

fn draw_camera(
    painter: &egui::Painter,
    view: &crate::render::View,
    layer: &bae_anim::EvaluatedLayer,
) {
    let m = layer
        .camera
        .map(|c| c.world_matrix)
        .unwrap_or(layer.world_matrix);
    let project = |x: f64, y: f64, z: f64| {
        view.project(m.transform_point3(DVec3::new(x, y, z)), true)
            .filter(|p| p.is_finite())
    };
    let s = 42.0;
    let base = [
        project(-s, -s * 0.62, -54.0),
        project(s, -s * 0.62, -54.0),
        project(s, s * 0.62, -54.0),
        project(-s, s * 0.62, -54.0),
    ];
    let apex = project(0.0, 0.0, 96.0);
    let stroke = Stroke::new(1.15, Color32::from_rgb(16, 16, 16));
    for i in 0..4 {
        if let (Some(a), Some(b)) = (base[i], base[(i + 1) % 4]) {
            painter.line_segment([a, b], stroke);
        }
        if let (Some(a), Some(tip)) = (base[i], apex) {
            painter.line_segment([a, tip], stroke);
        }
    }
    let roof = [
        project(-s * 0.45, -s * 0.62, -32.0),
        project(s * 0.45, -s * 0.62, -32.0),
        project(0.0, -s * 1.25, -6.0),
    ];
    if roof.iter().all(|p| p.is_some()) {
        painter.add(egui::Shape::convex_polygon(
            roof.iter().filter_map(|p| *p).collect(),
            Color32::from_rgb(16, 16, 16),
            Stroke::NONE,
        ));
    }
}

fn draw_light(
    painter: &egui::Painter,
    view: &crate::render::View,
    layer: &bae_anim::EvaluatedLayer,
) {
    let origin = layer.world_matrix.transform_point3(DVec3::ZERO);
    let Some(at) = view.project(origin, true).filter(|p| p.is_finite()) else {
        return;
    };
    let ink = Color32::from_rgb(20, 20, 20);
    if let Some((_, size)) = view.camera {
        let floor = DVec3::new(origin.x, size.y / 2.0, origin.z);
        if let Some(down) = view.project(floor, true).filter(|p| p.is_finite()) {
            painter.line_segment([at, down], Stroke::new(0.7, ink));
        }
    }
    painter.circle_stroke(at, 6.0, Stroke::new(1.0, ink));
    painter.circle_filled(at, 1.3, ink);
    for i in 0..8 {
        let a = i as f32 * std::f32::consts::TAU / 8.0;
        let d = vec2(a.cos(), a.sin());
        painter.line_segment([at + d * 7.0, at + d * 9.5], Stroke::new(0.9, ink));
    }
}

/// Factory 3D cursor and the object origin, both at the world origin.
fn draw_origin(painter: &egui::Painter, view: &crate::render::View) {
    let Some((_, size)) = view.camera else {
        return;
    };
    let origin = DVec3::new(size.x / 2.0, size.y / 2.0, 0.0);
    let Some(at) = view.project(origin, true).filter(|p| p.is_finite()) else {
        return;
    };
    painter.circle_filled(at, 2.4, theme::ORANGE);
    painter.circle_stroke(
        at,
        10.0,
        Stroke::new(1.15, Color32::from_rgb(230, 230, 230)),
    );
    let red = Color32::from_rgb(196, 64, 58);
    for (dir, color) in [
        (vec2(1.0, 0.0), red),
        (vec2(0.0, -1.0), theme::AXIS_Y),
        (vec2(-0.7, 0.7), theme::AXIS_Z),
    ] {
        painter.line_segment([at, at + dir * 7.0], Stroke::new(1.2, color));
    }
    for i in 0..8 {
        let a0 = i as f32 * std::f32::consts::TAU / 8.0;
        let a1 = a0 + 0.22;
        if i % 2 == 0 {
            painter.line_segment(
                [
                    at + vec2(a0.cos(), a0.sin()) * 10.0,
                    at + vec2(a1.cos(), a1.sin()) * 10.0,
                ],
                Stroke::new(1.3, red),
            );
        }
    }
}

fn store_nav_axes(ctx: &egui::Context, view: &crate::render::View) {
    let Some((camera, _)) = view.camera else {
        return;
    };
    // The gizmo shows the orthographic projection of the three unit axes.
    let rotation = camera.view();
    let axes = [DVec3::X, DVec3::Z, -DVec3::Y].map(|dir| {
        let v = rotation.transform_vector3(dir);
        (v.x as f32, v.y as f32)
    });
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("blend.nav_axes"), axes));
}

fn convex_hull(points: &[egui::Pos2]) -> Vec<egui::Pos2> {
    let mut pts: Vec<egui::Pos2> = points
        .iter()
        .copied()
        .filter(|p| p.x.is_finite() && p.y.is_finite())
        .collect();
    pts.sort_by(|a, b| {
        a.x.partial_cmp(&b.x)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.y.partial_cmp(&b.y).unwrap_or(std::cmp::Ordering::Equal))
    });
    pts.dedup_by(|a, b| (*a - *b).length_sq() < 0.01);
    if pts.len() < 3 {
        return pts;
    }
    let cross = |o: egui::Pos2, a: egui::Pos2, b: egui::Pos2| {
        (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x)
    };
    let mut lower = Vec::new();
    for p in &pts {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], *p) <= 0.0 {
            lower.pop();
        }
        lower.push(*p);
    }
    let mut upper = Vec::new();
    for p in pts.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], *p) <= 0.0 {
            upper.pop();
        }
        upper.push(*p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}
