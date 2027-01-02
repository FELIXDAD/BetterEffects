//! A free camera belongs to a viewport. Navigation never writes camera keys.
use super::input::{self, Action, Motion};
use crate::{render::View, viewer::view3d};
use bae_anim::{
    EvaluatedComp,
    glam::{DMat4, DVec2, DVec3},
};
use bae_render::camera::{Camera, OrthoView, Projection};
use egui::{Context, Event, Id, MouseWheelUnit, PointerButton, Pos2, Rect, Vec2};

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
    fn new(camera: Camera, size: DVec2) -> Self {
        let depth = camera.view().transform_point3((size * 0.5).extend(0.)).z;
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
            zoom: camera.zoom.max(1.),
            ortho: false,
            aligned: None,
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
    fn gesture(&mut self, motion: Motion, delta: Vec2, view: &View, drag_y: Option<f32>) {
        match motion {
            Motion::Orbit => {
                let step = input::profile()
                    .measured("orbit_degrees_per_point")
                    .expect("orbit calibration")
                    .to_radians();
                self.orbit(-f64::from(delta.x) * step, -f64::from(delta.y) * step);
            }
            Motion::Pan => self.pan(delta, view),
            Motion::Zoom => {
                if let Some(y) = drag_y {
                    // In Dolly mode the zoom factor depends on the distance
                    // from the press to the upper edge, not the viewport centre.
                    let margin = input::profile()
                        .measured("ctrl_middle_top_margin")
                        .expect("dolly calibration");
                    let factor = 1. + 2. * f64::from(delta.y) / (f64::from(y.max(0.)) + margin);
                    self.distance = (self.distance * factor).clamp(0.01, 1.0e8);
                } else {
                    self.zoom(-f64::from(delta.y) / 32.);
                }
            }
        }
    }
    fn command(&mut self, action: Action, view: &View, focus: Option<DVec3>) {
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
                        focus,
                    );
                } else {
                    self.rotation *= DMat4::from_rotation_y(std::f64::consts::PI);
                }
            }
            Pan(x, y) => self.pan(egui::vec2(-f32::from(x), f32::from(y)) * 32., view),
            Orbit(x, y) => {
                // Numpad steps preserve orthographic views. A free orbit
                // from an aligned view switches to perspective instead.
                self.aligned = None;
                self.orbit(f64::from(x) * step, -f64::from(y) * step);
            }
            Zoom(n) => self.zoom(f64::from(n)),
            Frame => {
                if let Some(point) = focus {
                    self.pivot = point;
                    self.distance = self.zoom * 0.65;
                }
            }
            _ => {}
        }
    }
}

#[derive(Clone)]
struct Navigation {
    world: Option<Rig>,
    active: bool,
    drag: Option<(Pos2, Motion, Rig, bool)>,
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

pub(super) fn enqueue(ctx: &Context, action: Action) {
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
    let mut area = area;
    if bae_ui::suite::workspace(ctx).as_deref() == Some("blender") {
        area.min.y += super::theme::HEADER;
        area.min.x += super::theme::TOOL_W;
    }
    let id = Id::new("blend.orbit");
    let (mut nav, commands) = ctx.data_mut(|d| {
        d.insert_temp(Id::new("blend.body"), area);
        (
            d.remove_temp::<Navigation>(id).unwrap_or_default(),
            d.remove_temp::<Vec<Action>>(Id::new("blend.navigation"))
                .unwrap_or_default(),
        )
    });
    let current = view3d::active_camera(comp, size);
    let initial = || Rig::new(current, size);
    let mut rig = nav.world.unwrap_or_else(initial);
    // One-shot factory user view. Orbit, pan and zoom after this stay theirs.
    if let Some(cam) = ctx.data(|d| d.get_temp::<Camera>(Id::new("blend.factory_eye"))) {
        if nav.drag.is_none() && commands.is_empty() {
            rig = Rig::new(cam, size);
            nav.active = false;
        }
        ctx.data_mut(|d| {
            d.remove::<Camera>(Id::new("blend.factory_eye"));
        });
    }
    for command in commands {
        if command == Action::Camera {
            nav.active = !nav.active;
            continue;
        }
        if nav.active {
            rig = initial();
        }
        nav.active = false;
        let bounds = ctx.data(|d| d.get_temp::<(DVec3, f64)>(Id::new("blend.object_focus")));
        rig.command(command, view, bounds.map(|(centre, _)| centre).or(focus));
        if command == Action::Frame
            && let Some((_, radius)) = bounds
            && radius > 0.
        {
            let short = f64::from(area.width().min(area.height()).max(1.));
            let fit = rig.zoom * f64::from(view.scale) * 2.4 / short;
            rig.distance =
                (radius * if rig.ortho { fit } else { fit.hypot(1.) }).clamp(0.01, 1.0e8);
        }
    }
    let hover = input::hovered(ctx);
    let transforming = ctx.data(|d| {
        d.get_temp::<bool>(Id::new("blend.transform"))
            .unwrap_or(false)
    });
    ctx.input_mut(|i| {
        if hover && !transforming {
            for event in &i.events {
                match event {
                    Event::PointerButton {
                        button: PointerButton::Middle,
                        pressed: true,
                        modifiers,
                        pos,
                        ..
                    } => {
                        if let Some(mode) = input::motion(*modifiers) {
                            if nav.active {
                                rig = initial();
                            }
                            nav.drag = Some((*pos, mode, rig, nav.active));
                        }
                    }
                    Event::MouseWheel {
                        unit,
                        delta,
                        modifiers,
                        ..
                    } => {
                        if nav.active {
                            rig = initial();
                        }
                        nav.active = false;
                        if *unit == MouseWheelUnit::Point {
                            if let Some(motion) = input::motion(*modifiers) {
                                rig.gesture(motion, *delta, view, None);
                            }
                        } else {
                            let n = if delta.y == 0. { delta.x } else { delta.y };
                            if modifiers.shift || modifiers.ctrl || modifiers.command {
                                rig.pan(
                                    if modifiers.shift {
                                        egui::vec2(n * 32., 0.)
                                    } else {
                                        egui::vec2(0., n * 32.)
                                    },
                                    view,
                                );
                            } else {
                                rig.zoom(f64::from(n));
                            }
                        }
                    }
                    Event::Zoom(factor) if *factor > 0. => {
                        if nav.active {
                            rig = initial();
                        }
                        nav.active = false;
                        rig.distance = (rig.distance / f64::from(*factor)).clamp(0.01, 1.0e8);
                    }
                    _ => {}
                }
            }
        }
        if let Some((origin, motion, base, was_active)) = nav.drag {
            if i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
                || i.pointer.secondary_pressed()
            {
                rig = base;
                nav.active = was_active;
                nav.drag = None;
            } else {
                if let Some(at) = i.pointer.interact_pos()
                    && at != origin
                {
                    rig = base;
                    rig.gesture(motion, at - origin, view, Some(origin.y - area.top()));
                    nav.active = false;
                }
                if !i.pointer.button_down(PointerButton::Middle) {
                    nav.drag = None;
                }
            }
        }
    });
    if nav.drag.is_some() {
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    nav.world = Some(rig);
    let free = (!nav.active).then(|| rig.camera());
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orbit_preserves_pivot_and_projection_preserves_screen_size() {
        let size = DVec2::new(1920., 1080.);
        let mut rig = Rig::new(Camera::default_for(1920, 1080, 1.), size);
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
