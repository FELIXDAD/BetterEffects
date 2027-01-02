//! Modal transformations. Blender's axes are X, Z, -Y in composition space.
use super::{input::Action, units::Units};
use crate::{common, render::View, session::SharedSession};
use bae_anim::glam::{DMat4, DVec3, EulerRot};
use bae_model::{PrimPath, Time, Value};
use bae_motion::query;
use egui::{Context, Id, Pos2};

/// X is stored X, floor Y is stored Z, up Z is negative stored Y.
fn position_axis(axis: usize) -> (usize, f64) {
    match axis {
        1 => (2, 1.0),
        2 => (1, -1.0),
        _ => (0, 1.0),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Constraint {
    pub axis: usize,
    pub plane: bool,
    pub local: bool,
}
#[derive(Clone)]
pub struct Target {
    pub origin: DVec3,
    pub parent: DMat4,
    pub world: DMat4,
    pub vertices: Option<super::selection::Vertices>,
    pub objects: Option<super::objects::Batch>,
}
#[derive(Clone)]
pub struct Drag {
    pub layer: PrimPath,
    pub attr: &'static str,
    base: DVec3,
    constraint: Option<Constraint>,
    start: Pos2,
    pub time: Time,
    pub typed: String,
    projection: View,
    target: Target,
    units: Units,
}
impl Drag {
    pub fn begin(
        ctx: &Context,
        stage: &bae_model::Stage,
        comp: &PrimPath,
        path: &PrimPath,
        time: Time,
        action: Action,
    ) -> Option<Self> {
        if query::is_locked(stage, path) {
            return None;
        }
        let attr = match action {
            Action::Grab => "transform:position",
            Action::Rotate => "transform:orientation",
            Action::Scale => "transform:scale",
            _ => return None,
        };
        let base = match common::current_value(
            common::EvalCache::default().get(stage),
            stage,
            path,
            attr,
            time,
        ) {
            Some(Value::Vec3(v)) => DVec3::from_array(v),
            None if action == Action::Rotate => DVec3::ZERO,
            None if action == Action::Scale => DVec3::splat(100.),
            _ => return None,
        };
        let projection = ctx.data(|d| d.get_temp::<View>(Id::new("blend.projection")))?;
        let target = ctx.data(|d| d.get_temp::<Target>(Id::new(("blend.target", path))))?;
        let editing = ctx.data(|d| {
            d.get_temp::<bool>(Id::new("blend.mesh"))
                .unwrap_or_default()
        });
        if editing && target.vertices.is_none() {
            return None;
        }
        let base = if editing || target.objects.is_some() {
            if action == Action::Scale {
                DVec3::splat(100.)
            } else {
                DVec3::ZERO
            }
        } else {
            base
        };
        Some(Self {
            layer: path.clone(),
            attr,
            base,
            constraint: None,
            start: ctx.pointer_hover_pos()?,
            time,
            typed: String::new(),
            projection,
            target,
            units: Units::of(stage, comp),
        })
    }
    pub fn input(&mut self, action: Action) {
        match action {
            Action::Lock(axis) | Action::Plane(axis) => {
                let plane =
                    matches!(action, Action::Plane(_)) && self.attr != "transform:orientation";
                self.constraint = match self.constraint {
                    Some(c) if c.axis == axis && c.plane == plane => {
                        (!c.local).then_some(Constraint { local: true, ..c })
                    }
                    _ => Some(Constraint {
                        axis,
                        plane,
                        local: false,
                    }),
                };
            }
            Action::Character('-') => {
                if self.typed.starts_with('-') {
                    self.typed.remove(0);
                } else {
                    self.typed.insert(0, '-');
                }
            }
            Action::Character(c)
                if self.typed.len() < 20 && (c != '.' || !self.typed.contains('.')) =>
            {
                self.typed.push(c)
            }
            Action::Erase => {
                self.typed.pop();
            }
            _ => {}
        }
    }
    fn axis(&self, c: Constraint) -> DVec3 {
        let (index, sign) = position_axis(c.axis);
        let dir = DVec3::AXES[index] * sign;
        if c.local {
            self.target.world.transform_vector3(dir).normalize_or(dir)
        } else {
            dir
        }
    }
    pub fn value(&self, mouse: Pos2, precision: bool, snap: bool) -> [f64; 3] {
        let Some((camera, size)) = self.projection.camera else {
            return self.base.to_array();
        };
        let number = self.typed.parse::<f64>().ok().filter(|n| n.is_finite());
        let delta = mouse - self.start;
        let centre = self
            .projection
            .project(self.target.origin, true)
            .unwrap_or(self.start);
        let (a, b) = (self.start - centre, mouse - centre);
        let fine = if precision { 0.1 } else { 1. };
        let quantize = |v: f64, step: f64| if snap { (v / step).round() * step } else { v };
        let value = match self.attr {
            "transform:position" => {
                let depth = camera.view().transform_point3(self.target.origin).z;
                let at = |p| camera.unproject(self.projection.to_comp(p), depth, size);
                let mut movement = (at(mouse) - at(self.start)) * fine;
                if let Some(c) = self.constraint {
                    let direction = self.axis(c);
                    if c.plane {
                        movement -= direction * direction.dot(movement);
                    } else {
                        let screen =
                            direction - camera.direction() * camera.direction().dot(direction);
                        let projected = if screen.length_squared() < 5f64.to_radians().sin().powi(2)
                        {
                            // Looking along the locked axis, only screen height
                            // counts. The signed quadratic response is in metres.
                            let down = camera.world.y_axis.truncate().normalize_or(DVec3::Y);
                            let metres = 2. * movement.dot(down) / self.units.ppm;
                            metres * metres.abs() * self.units.ppm
                        } else {
                            movement.dot(screen) / screen.length_squared()
                        };
                        movement = direction
                            * number.map_or_else(
                                || quantize(projected, self.units.ppm * fine),
                                |n| n * self.units.ppm,
                            );
                    }
                }
                if self.constraint.is_none_or(|c| c.plane) {
                    if let Some(n) = number {
                        let fallback = if self.constraint.is_some_and(|c| c.axis == 0) {
                            DVec3::Z
                        } else {
                            DVec3::X
                        };
                        movement = movement.normalize_or(fallback) * n * self.units.ppm;
                    } else if snap {
                        movement =
                            (movement / (self.units.ppm * fine)).round() * (self.units.ppm * fine);
                    }
                }
                let parent = self.target.parent.inverse();
                self.base + parent.transform_vector3(movement)
            }
            "transform:scale" => {
                let ratio = if a.length() > 2. {
                    f64::from(b.length() / a.length()) * if a.dot(b) < 0. { -1. } else { 1. }
                } else {
                    1. + f64::from(delta.x - delta.y) / 150.
                };
                let factor =
                    number.unwrap_or_else(|| quantize(1. + (ratio - 1.) * fine, 0.1 * fine));
                let mut value = self.base;
                for i in 0..3 {
                    if self
                        .constraint
                        .is_none_or(|c| (i == position_axis(c.axis).0) != c.plane)
                    {
                        value[i] *= factor;
                    }
                }
                value
            }
            _ => {
                let axis = self
                    .constraint
                    .map_or(-camera.direction(), |c| self.axis(c));
                let sign = if camera.direction().dot(axis) > 0. {
                    -1.
                } else {
                    1.
                };
                let degrees = if a.length() > 2. {
                    f64::from((a.y * b.x - a.x * b.y).atan2(a.dot(b)).to_degrees()) * sign
                } else {
                    f64::from(delta.x - delta.y) * 0.5
                };
                let angle = number
                    .unwrap_or_else(|| quantize(degrees * fine, if precision { 1. } else { 5. }));
                let local = self
                    .target
                    .parent
                    .inverse()
                    .transform_vector3(axis)
                    .normalize_or(axis);
                let matrix = DMat4::from_axis_angle(local, angle.to_radians())
                    * bae_render::camera::xyz_rotation(self.base);
                let (x, y, z) = matrix.to_euler(EulerRot::XYZ);
                DVec3::new(x, y, z).map(f64::to_degrees)
            }
        };
        if value.is_finite() {
            value.to_array()
        } else {
            self.base.to_array()
        }
    }

    pub fn display(&self, value: [f64; 3]) -> [f64; 3] {
        let mut units = self.units;
        if self.target.vertices.is_some() || self.target.objects.is_some() {
            units.centre = [0.; 3];
        }
        units.display(self.attr, value)
    }

    pub fn hint(&self) -> String {
        let Some(c) = self.constraint else {
            return "XYZ".into();
        };
        let axis = if c.plane {
            ["YZ", "XZ", "XY"][c.axis]
        } else {
            ["X", "Y", "Z"][c.axis]
        };
        if c.local {
            format!("{} {axis}", super::text("Local"))
        } else {
            axis.into()
        }
    }
    pub fn apply(
        &self,
        cx: &mut bae_ui::PanelContext<'_>,
        session: &SharedSession,
        value: [f64; 3],
        finish: bool,
    ) {
        if let Some(batch) = &self.target.objects {
            let values = batch.change(self.attr, value, self.target.origin);
            batch.apply(cx, session, self, values, finish);
        } else if let Some(vertices) = &self.target.vertices {
            let value = vertices.modify(self.attr, value, &self.target);
            if finish {
                self.cancel(cx, session);
                cx.invoke_with(
                    "attr.set",
                    serde_json::json!({"path":self.layer,"attr":"mesh:offsets","value":value}),
                );
            } else {
                common::apply_edit(
                    cx,
                    session,
                    &self.layer,
                    "mesh:offsets",
                    self.time,
                    common::Edit::Live(value),
                );
            }
        } else {
            let edit = if finish {
                common::Edit::Commit(Value::Vec3(value))
            } else {
                common::Edit::Live(Value::Vec3(value))
            };
            let peers: Vec<_> = session
                .lock()
                .selected_layers
                .iter()
                .filter(|p| **p != self.layer && !query::is_locked(cx.stage, p))
                .cloned()
                .collect();
            common::apply_edit_with(cx, session, &self.layer, self.attr, self.time, edit, &peers);
        }
    }
    pub fn cancel(&self, cx: &mut bae_ui::PanelContext<'_>, session: &SharedSession) {
        let attr = if self.target.objects.is_some() {
            "model:preview"
        } else if self.target.vertices.is_some() {
            "mesh:offsets"
        } else {
            self.attr
        };
        common::apply_edit(
            cx,
            session,
            &self.layer,
            attr,
            self.time,
            common::Edit::Cancel,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bae_anim::glam::DVec2;
    use egui::pos2;

    fn drag(attr: &'static str) -> Drag {
        Drag {
            layer: PrimPath::new("/layers/Cube").unwrap(),
            attr,
            base: if attr == "transform:scale" {
                DVec3::splat(100.)
            } else {
                DVec3::ZERO
            },
            constraint: None,
            start: pos2(700., 300.),
            time: Time::ZERO,
            typed: String::new(),
            projection: View {
                origin: Pos2::ZERO,
                scale: 1.,
                aspect: 1.,
                point: 1.,
                camera: Some((
                    bae_render::Camera::default_for(1000, 600, 1.),
                    DVec2::new(1000., 600.),
                )),
            },
            units: Units {
                ppm: super::super::units::DEFAULT_PPM,
                centre: [500., 300., 0.],
            },
            target: Target {
                origin: DVec3::new(500., 300., 0.),
                world: DMat4::IDENTITY,
                parent: DMat4::IDENTITY,
                vertices: None,
                objects: None,
            },
        }
    }

    #[test]
    fn orthographic_grabs_follow_view_axes_and_use_vertical_depth() {
        use bae_render::camera::OrthoView::*;
        for (view, right, up, depth) in [
            (Front, DVec3::X, -DVec3::Y, 1),
            (Right, DVec3::Z, -DVec3::Y, 0),
            (Back, -DVec3::X, -DVec3::Y, 1),
            (Bottom, DVec3::X, -DVec3::Z, 2),
        ] {
            let mut d = drag("transform:position");
            d.projection.camera = Some((
                bae_render::Camera::orthographic(view, d.target.origin, 0.370863),
                DVec2::new(1000., 600.),
            ));
            let moved = |drag: &Drag, delta| {
                DVec3::from_array(drag.value(drag.start + delta, false, false))
            };
            let x = egui::vec2(100., 0.);
            let y = egui::vec2(0., -100.);
            assert!(moved(&d, x).distance(right * 269.64) < 0.02);
            assert!(moved(&d, y).distance(up * 269.64) < 0.02);
            d.input(Action::Lock(depth));
            assert!(moved(&d, x).length() < 1e-8);
            let dir = d.axis(d.constraint.unwrap());
            assert!((moved(&d, y).dot(dir) + 2908.26).abs() < 0.1);
        }
    }

    #[test]
    fn typed_metres_and_locks_use_blender_axes() {
        let mut d = drag("transform:position");
        d.input(Action::Lock(2));
        for c in "-1.255".chars() {
            d.input(Action::Character(c));
        }
        d.input(Action::Erase);
        assert_eq!(d.value(d.start, false, false), [0., 125., 0.]);
        d.units.ppm = 330.;
        assert_eq!(d.value(d.start, false, false), [0., 412.5, 0.]);
        d.units.ppm = 100.;
        d.target.world = DMat4::from_rotation_z(std::f64::consts::FRAC_PI_2);
        d.input(Action::Lock(2));
        assert!(d.constraint.unwrap().local);
        let value = d.value(d.start, false, false);
        assert!((value[0] + 125.).abs() < 1e-8 && value[1].abs() < 1e-8);
        d.input(Action::Lock(2));
        assert_eq!(d.constraint, None);
    }

    #[test]
    fn scale_plane_and_rotation_use_the_same_vertical_axis() {
        let mut d = drag("transform:scale");
        d.input(Action::Plane(2));
        d.input(Action::Character('2'));
        assert_eq!(d.value(d.start, false, false), [200., 100., 200.]);
        let mut d = drag("transform:orientation");
        d.input(Action::Lock(2));
        d.typed = "30".into();
        assert!((d.value(d.start, false, false)[1] + 30.).abs() < 1e-8);
    }

    #[test]
    fn drag_delta_scales_in_view_space_and_respects_parent_scale() {
        let mut d = drag("transform:position");
        d.target.parent = DMat4::from_scale(DVec3::splat(2.));
        let p = d.start + egui::vec2(80., 0.);
        for (shift, ctrl, expected) in [(false, false, 40.), (true, false, 4.), (false, true, 50.)]
        {
            assert!((d.value(p, shift, ctrl)[0] - expected).abs() < 1e-8);
        }
    }
}
