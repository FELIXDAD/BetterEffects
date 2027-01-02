//! A free camera belongs to a viewport. Navigation never writes camera keys.
use super::input::{self, Action, Motion};
use crate::{render::View, viewer::view3d};
use bae_anim::{
    EvaluatedComp,
    glam::{DMat4, DVec2, DVec3},
};
use bae_render::camera::{Camera, OrthoView, Projection};
use egui::{Context, Event, Id, MouseWheelUnit, PointerButton, Pos2, Rect, Vec2};

fn natural_scroll() -> bool {
    #[cfg(target_os = "macos")]
    return bae_platform::registry::natural_scrolling();
    #[cfg(not(target_os = "macos"))]
    true
}

#[derive(Clone, Copy)]
struct Rig {
    pivot: DVec3,
    rotation: DMat4,
    distance: f64,
    zoom: f64,
    ortho: bool,
    aligned: Option<OrthoView>,
}
impl Rig {
    fn from_camera(camera: Camera, point: DVec3, zoom: f64) -> Self {
        let depth = camera.view().transform_point3(point).z;
        let distance = if depth > 1. {
            depth
        } else {
            camera.zoom.max(1.)
        };
        let rotation = DMat4::from_cols(
            camera
                .world
                .x_axis
                .truncate()
                .normalize_or(DVec3::X)
                .extend(0.),
            camera
                .world
                .y_axis
                .truncate()
                .normalize_or(DVec3::Y)
                .extend(0.),
            camera.direction().extend(0.),
            bae_anim::glam::DVec4::W,
        );
        Self {
            pivot: camera.position() + camera.direction() * distance,
            rotation,
            distance,
            zoom: zoom.max(1.),
            ortho: false,
            aligned: None,
        }
    }
    fn factory(units: super::units::Units, zoom: f64) -> Self {
        // Blender 5.1 startup User Perspective, distinct from the scene camera.
        let pivot = DVec3::from_array(
            units.stored("transform:position", [-0.02069325, -0.04602547, 0.00066943]),
        );
        let forward = DVec3::new(-0.8188282, 0.445779, 0.3616649);
        Self {
            pivot,
            distance: 18.38804817 * units.ppm,
            rotation: bae_render::camera::look_at(forward),
            aligned: None,
            ortho: false,
            zoom,
        }
    }

    fn camera(self) -> Camera {
        let position = if self.ortho {
            self.pivot
        } else {
            self.pivot - self.rotation.z_axis.truncate() * self.distance
        };
        let mut camera = Camera::new(DMat4::from_translation(position) * self.rotation, self.zoom);
        if self.ortho {
            camera.projection = Projection::Orthographic {
                scale: self.zoom / self.distance,
            };
        }
        camera
    }
    fn orbit(&mut self, dx: f64, dy: f64) {
        if self.aligned.take().is_some() {
            self.ortho = false;
        }
        self.rotation = DMat4::from_rotation_y(-dx) * self.rotation * DMat4::from_rotation_x(dy);
    }
    fn keep_anchor(&mut self, original: Self, anchor: Option<DVec3>) {
        if let Some(point) = anchor {
            let local = original
                .rotation
                .transpose()
                .transform_vector3(original.pivot - point);
            self.pivot = point + self.rotation.transform_vector3(local);
        }
    }

    fn pan(&mut self, delta: Vec2, view: &View) {
        let units = self.distance / (self.zoom * f64::from(view.scale).max(0.0001));
        self.pivot -= self.rotation.transform_vector3(DVec3::new(
            f64::from(delta.x / view.aspect),
            f64::from(delta.y),
            0.,
        )) * units;
    }
    fn zoom(&mut self, notches: f64) {
        let step = input::profile()
            .measured("wheel")
            .expect("wheel calibration");
        self.distance = (self.distance * step.powf(-notches)).clamp(0.01, 1.0e8);
    }
    fn gesture(&mut self, motion: Motion, delta: Vec2, view: &View, drag_y: f32, density: f32) {
        match motion {
            Motion::Orbit => {
                let step = input::profile()
                    .measured("orbit_degrees_per_point")
                    .expect("orbit calibration")
                    .to_radians();
                let reverse = if self.rotation.y_axis.y < -1e-6 {
                    -1.
                } else {
                    1.
                };
                self.orbit(
                    -f64::from(delta.x) * step * reverse,
                    -f64::from(delta.y) * step,
                );
            }
            Motion::Pan => self.pan(delta, view),
            Motion::Zoom => {
                // Blender's inclusive region top is one physical pixel inside the window.
                let margin = input::profile()
                    .measured("ctrl_middle_top_margin")
                    .expect("dolly calibration");
                let denominator =
                    (f64::from(drag_y - density.recip()) + margin * f64::from(density)).max(1.);
                let factor = 1. + 2. * f64::from(delta.y) / denominator;
                self.distance = (self.distance * factor).clamp(0.01, 1.0e8);
            }
        }
    }
    fn command(&mut self, action: Action, view: &View, density: f32) {
        use Action::*;
        let step = input::profile()
            .measured("keypad_orbit_degrees")
            .expect("keypad calibration")
            .to_radians();
        match action {
            Axis(axis) => {
                self.aligned = Some(axis);
                self.rotation = axis.rotation();
                self.ortho = true;
            }
            Projection => {
                self.ortho = !self.ortho;
                self.aligned = None;
            }
            Opposite => {
                if let Some(axis) = self.aligned {
                    use OrthoView::*;
                    self.command(
                        Axis(match axis {
                            Front => Back,
                            Back => Front,
                            Left => Right,
                            Right => Left,
                            Top => Bottom,
                            Bottom => Top,
                        }),
                        view,
                        density,
                    );
                } else {
                    self.rotation = DMat4::from_rotation_y(std::f64::consts::PI) * self.rotation;
                }
            }
            Pan(x, y) => self.pan(
                egui::vec2(-f32::from(x) * 32., f32::from(y) * 25.) / density,
                view,
            ),
            Orbit(x, y) => {
                // Numpad steps preserve orthographic views. A free orbit
                // from an aligned view switches to perspective instead.
                self.aligned = None;
                self.orbit(f64::from(x) * step, -f64::from(y) * step);
            }
            Zoom(n) => self.zoom(f64::from(n)),
            _ => {}
        }
    }
}

#[derive(Clone, Copy)]
struct Drag {
    origin: Pos2,
    motion: Motion,
    base: Rig,
    button: PointerButton,
    anchor: Option<DVec3>,
    restore: Option<Rig>,
    started: bool,
}

#[derive(Clone)]
struct Navigation {
    world: Option<Rig>,
    active: bool,
    drag: Option<Drag>,
}
impl Default for Navigation {
    fn default() -> Self {
        Self {
            world: None,
            active: true,
            drag: None,
        }
    }
}
pub(super) fn caption(ctx: &Context) -> &'static str {
    let nav = ctx
        .data(|d| d.get_temp::<Navigation>(Id::new("blend.orbit")))
        .unwrap_or_default();
    if nav.active {
        return "Camera Perspective";
    }
    let Some(rig) = nav.world.filter(|r| r.ortho) else {
        return "User Perspective";
    };
    match rig.aligned {
        Some(OrthoView::Front) => "Front Orthographic",
        Some(OrthoView::Back) => "Back Orthographic",
        Some(OrthoView::Top) => "Top Orthographic",
        Some(OrthoView::Bottom) => "Bottom Orthographic",
        Some(OrthoView::Right) => "Right Orthographic",
        Some(OrthoView::Left) => "Left Orthographic",
        None => "User Orthographic",
    }
}

pub(super) fn click_axis(ctx: &Context, axis: OrthoView) {
    let aligned = ctx
        .data(|d| d.get_temp::<Navigation>(Id::new("blend.orbit")))
        .filter(|n| !n.active)
        .and_then(|n| n.world?.aligned);
    enqueue(
        ctx,
        if aligned == Some(axis) {
            Action::Opposite
        } else {
            Action::Axis(axis)
        },
    );
}

pub(super) fn enqueue(ctx: &Context, action: Action) {
    ctx.request_repaint();
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Vec<Action>>(Id::new("blend.navigation"))
            .push(action)
    });
}

pub(super) fn reset(ctx: &Context) {
    ctx.data_mut(|d| {
        d.remove::<Navigation>(Id::new("blend.orbit"));
        d.remove::<Vec<Action>>(Id::new("blend.navigation"));
        d.remove::<View>(Id::new("blend.projection"));
        d.remove::<Rect>(Id::new("blend.body"));
        d.remove::<Pos2>(Id::new("blend.ball"));
        d.remove::<(DVec3, f64)>(Id::new("blend.object_focus"));
    });
}

pub(crate) fn navigate(
    ctx: &Context,
    comp: &EvaluatedComp,
    view: &View,
    size: DVec2,
    area: Rect,
    focus: Option<DVec3>,
) -> Option<Camera> {
    let blender = bae_ui::suite::workspace(ctx).as_deref() == Some("blender");
    let mut body = area;
    if blender {
        body.min.y += super::theme::HEADER;
        body.min.x += super::theme::TOOL_W;
    }
    let id = Id::new("blend.orbit");
    let (mut nav, commands, units, bounds, around, ball) = ctx.data_mut(|d| {
        d.insert_temp(Id::new("blend.body"), body);
        (
            d.remove_temp::<Navigation>(id).unwrap_or_default(),
            d.remove_temp::<Vec<Action>>(Id::new("blend.navigation"))
                .unwrap_or_default(),
            d.get_temp::<super::units::Units>(Id::new("blend.units")),
            d.get_temp::<(DVec3, f64)>(Id::new("blend.object_focus")),
            d.get_temp::<bool>(Id::new("blend.orbit_selection"))
                .unwrap_or_default(),
            d.get_temp::<Pos2>(Id::new("blend.ball")),
        )
    });
    let density = ctx.pixels_per_point().max(0.01);
    let current = view3d::active_camera(comp, size);
    let long = area.width().max(area.height()).max(1.);
    let short = area.width().min(area.height()).max(1.);
    // The full region (including overlays) spans two sensor widths at 50 mm.
    let zoom = if blender {
        f64::from(long) * 25. / (36. * f64::from(view.scale).max(0.0001))
    } else {
        current.zoom
    };
    let mut rig = nav.world.unwrap_or_else(|| {
        // The AE-style arrangement also starts with an independent rig.
        // Match its composition framing until the first navigation input.
        nav.active = false;
        if blender && let Some(units) = units {
            return Rig::factory(units, zoom);
        }
        Rig::from_camera(current, (size * 0.5).extend(0.), zoom)
    });
    rig.zoom = zoom;
    let selected = bounds.map(|b| b.0).or(focus);
    let anchor = selected.filter(|_| around);
    let initial = |rig: Rig| Rig::from_camera(current, rig.pivot, zoom);
    for command in commands {
        nav.drag = None;
        if command == Action::Camera {
            nav.active = !nav.active;
            continue;
        }
        if nav.active {
            rig = initial(rig);
        }
        nav.active = false;
        let old = rig;
        rig.command(command, view, density);
        if matches!(
            command,
            Action::Orbit(..) | Action::Opposite | Action::Axis(_)
        ) {
            rig.keep_anchor(old, anchor);
        }
        if command == Action::Frame
            && let Some(point) = selected
        {
            rig.pivot = point;
            if let Some((_, radius)) = bounds
                && radius > 0.
            {
                rig.distance =
                    (radius * 1.4 * (50. / 36.) * f64::from(long / short)).clamp(0.01, 1.0e8);
            }
        }
    }
    let hover = input::hovered(ctx);
    let transforming = ctx.data(|d| {
        d.get_temp::<bool>(Id::new("blend.transform"))
            .unwrap_or(false)
    });
    ctx.input_mut(|i| {
        if !transforming {
            for event in &i.events {
                match event {
                    Event::PointerButton {
                        button,
                        pressed: true,
                        modifiers,
                        pos,
                        ..
                    } if body.contains(*pos) && nav.drag.is_none() => {
                        let mode = match button {
                            PointerButton::Middle => input::motion(*modifiers),
                            PointerButton::Primary
                                if blender && ball.is_some_and(|c| c.distance(*pos) <= 34.) =>
                            {
                                Some(Motion::Orbit)
                            }
                            _ => None,
                        };
                        if let Some(motion) = mode {
                            let restore = nav.active.then_some(rig);
                            if nav.active {
                                rig = initial(rig);
                                nav.active = false;
                            }
                            nav.drag = Some(Drag {
                                origin: *pos,
                                motion,
                                base: rig,
                                button: *button,
                                started: false,
                                anchor: anchor.filter(|_| motion == Motion::Orbit),
                                restore,
                            });
                        }
                    }
                    Event::MouseWheel {
                        unit,
                        delta,
                        modifiers,
                        ..
                    } if hover => {
                        if nav.active {
                            rig = initial(rig);
                            nav.active = false;
                        }
                        if *unit == MouseWheelUnit::Point {
                            if let Some(motion) = input::motion(*modifiers) {
                                let old = rig;
                                let y =
                                    i.pointer.hover_pos().unwrap_or(area.center()).y - area.top();
                                // Orbit follows the fingers, pan follows system scrolling.
                                let delta = if motion == Motion::Orbit && !natural_scroll() {
                                    -*delta
                                } else {
                                    *delta
                                };
                                rig.gesture(motion, delta, view, y, density);
                                if motion == Motion::Orbit {
                                    rig.keep_anchor(old, anchor);
                                }
                            }
                        } else {
                            let n = if delta.y == 0. { delta.x } else { delta.y };
                            if modifiers.shift || modifiers.ctrl || modifiers.command {
                                let distance = if modifiers.shift {
                                    egui::vec2(n * 32., 0.)
                                } else {
                                    egui::vec2(0., n * 25.)
                                };
                                rig.pan(distance / density, view);
                            } else {
                                rig.zoom(f64::from(n));
                            }
                        }
                    }
                    Event::Zoom(factor) if hover && *factor > 0. => {
                        if nav.active {
                            rig = initial(rig);
                            nav.active = false;
                        }
                        // winit's pinch is exp(magnification). Cocoa's navigation
                        // events quantize the same gesture into physical pixels.
                        let offset = -(factor.ln() * 125. + 0.1).trunc() / density;
                        let y = i.pointer.hover_pos().unwrap_or(area.center()).y - area.top();
                        rig.gesture(
                            Motion::Zoom,
                            egui::vec2(0., offset),
                            view,
                            y - offset,
                            density,
                        );
                    }
                    _ => {}
                }
            }
        }
        if let Some(drag) = nav.drag {
            if i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
                || i.pointer.secondary_pressed()
            {
                rig = drag.restore.unwrap_or(drag.base);
                nav.active = drag.restore.is_some();
                nav.drag = None;
            } else {
                if let Some(at) = i.pointer.interact_pos() {
                    rig = drag.base;
                    if drag.button == PointerButton::Primary && !drag.started {
                        // A gizmo press can still be an axis click. Blender
                        // starts measuring rotation at the drag threshold.
                        if at.distance(drag.origin) > 3. {
                            nav.drag = Some(Drag {
                                origin: at,
                                started: true,
                                ..drag
                            });
                        }
                    } else if at != drag.origin {
                        rig.gesture(
                            drag.motion,
                            at - drag.origin,
                            view,
                            drag.origin.y - area.top(),
                            density,
                        );
                        rig.keep_anchor(drag.base, drag.anchor);
                    }
                }
                if !i.pointer.button_down(drag.button) {
                    nav.drag = None;
                }
            }
        }
    });
    if nav.drag.is_some() {
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    nav.world = Some(rig);
    let free = if nav.active && blender {
        let mut camera = current;
        camera.zoom *= zoom / (size.x * comp.pixel_aspect * 50. / 36.);
        Some(camera)
    } else {
        (!nav.active).then(|| rig.camera())
    };
    let projection = View {
        camera: Some((free.unwrap_or(current), size)),
        ..*view
    };
    ctx.data_mut(|d| {
        d.insert_temp(Id::new("blend.projection"), projection);
        d.insert_temp(id, nav);
    });
    free
}

#[cfg(feature = "preview-tour")]
pub(super) fn inspect(
    ctx: &Context,
    view: &View,
    comp: &EvaluatedComp,
) -> Option<serde_json::Value> {
    let (camera, size) = view.camera?;
    let (nav, ball, axes, around) = ctx.data(|d| {
        (
            d.get_temp::<Navigation>(Id::new("blend.orbit")),
            d.get_temp::<Pos2>(Id::new("blend.ball")),
            d.get_temp::<[(f32, f32); 3]>(Id::new("blend.nav_axes")),
            d.get_temp::<bool>(Id::new("blend.orbit_selection"))
                .unwrap_or_default(),
        )
    });
    let nav = nav?;
    let rig = nav.world?;
    let centre = |key| {
        ctx.data(|d| d.get_temp::<Pos2>(Id::new(key)))
            .map(|p| [p.x, p.y])
    };
    Some(serde_json::json!({
        "distance":rig.distance, "pivot":rig.pivot.to_array(), "active":nav.active,
        "zoom":camera.zoom, "scale":view.scale, "density":ctx.pixels_per_point(),
        "natural":natural_scroll(),
        "viewMenu":centre("blend.viewMenu"), "orbitToggle":centre("blend.orbitToggle"),
        "sceneCamera":view3d::active_camera(comp,size).world.to_cols_array(),
        "around":around, "ball":ball.map(|p| [p.x,p.y]), "axes":axes
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn startup() -> (Rig, View) {
        let rig = Rig::factory(
            super::super::units::Units {
                ppm: 100.,
                centre: [960., 540., 0.],
            },
            982. * 25. / 36.,
        );
        let view = View {
            origin: Pos2::ZERO,
            scale: 1.,
            aspect: 1.,
            point: 1.,
            camera: None,
        };
        (rig, view)
    }

    #[test]
    fn factory_turntable_matches_measured_world_axes_and_selection_centre() {
        let (start, view) = startup();
        // Blender 5.1.0, 1964 by 1388 backing pixels, 2x. Camera forward
        // vectors are expressed here in the composition's X,-Z,Y basis.
        for (x, y, expected) in [
            (100., 0., [-0.394785, 0.4457789, 0.8033839]),
            (-100., 0., [-0.8597, 0.445779, -0.2493]),
            (0., -100., [-0.8893712, -0.2339003, 0.3928227]),
            (0., 100., [-0.3651, 0.9169, 0.1613]),
        ] {
            let mut rig = start;
            rig.gesture(Motion::Orbit, Vec2::new(x, y), &view, 347., 2.);
            assert!(
                rig.camera()
                    .direction()
                    .distance(DVec3::from_array(expected))
                    < 0.00015
            );
            assert_eq!(rig.pivot, start.pivot);
            if x == 100. {
                rig.keep_anchor(start, Some(DVec3::new(1160., 540., 100.)));
                assert!(
                    rig.pivot
                        .distance(DVec3::new(937.96869, 539.93307, 149.75747))
                        < 0.001
                );
            }
        }
        let mut inverted = start;
        inverted.rotation = DMat4::from_rotation_x(std::f64::consts::PI);
        inverted.gesture(Motion::Orbit, Vec2::new(100., 0.), &view, 347., 2.);
        assert!(inverted.camera().direction().x > 0.64);
    }

    #[test]
    fn keypad_and_dolly_use_physical_pixels_and_the_full_region() {
        let (start, view) = startup();
        let mut rig = start;
        rig.command(Action::Opposite, &view, 2.);
        assert!((rig.camera().direction().y - start.camera().direction().y).abs() < 1e-8);
        for (dy, dist) in [(-100., 8.07217), (100., 28.70392)] {
            let mut rig = start;
            rig.gesture(Motion::Zoom, Vec2::new(0., dy), &view, 347., 2.);
            assert!((rig.distance / 100. - dist).abs() < 0.00002);
        }
        for density in [1., 2.] {
            let mut rig = start;
            rig.command(Action::Pan(-1, 0), &view, density);
            let d = rig.camera().project(start.pivot, DVec2::ZERO).unwrap();
            assert!((d.x - 32. / f64::from(density)).abs() < 1e-8);
        }
    }

    #[test]
    fn orbit_preserves_pivot_and_projection_preserves_screen_size() {
        let size = DVec2::new(1920., 1080.);
        let camera = Camera::default_for(1920, 1080, 1.);
        let mut rig = Rig::from_camera(camera, (size * 0.5).extend(0.), camera.zoom);
        let pivot = rig.pivot;
        rig.orbit(0.5, 0.28);
        let point = pivot + rig.rotation.x_axis.truncate() * 105.;
        let px = rig.camera().project(point, size).unwrap();
        assert!(
            rig.camera()
                .project(pivot, size)
                .unwrap()
                .distance(size / 2.)
                < 1e-8
        );
        rig.ortho = true;
        assert!(rig.camera().project(point, size).unwrap().distance(px) < 1e-8);
        rig.zoom(1.);
        assert!(
            rig.camera()
                .project(point, size)
                .unwrap()
                .distance(size / 2.)
                > 105.
        );
    }
}
