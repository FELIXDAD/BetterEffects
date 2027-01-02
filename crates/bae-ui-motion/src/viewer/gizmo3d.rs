//! The 3D gizmo of a selected 3D, camera or light layer, as AE 26 draws its
//! 3D Gizmo modes (measured on AE 26.2.1, 100 % zoom; sizes in points):
//!
//! - Universal (the default): red X, green Y and blue Z arrows (115 long, 3
//!   wide, light tips) move along one axis, a light square on each axis at
//!   75/115 of that scales along it, and three quarter arcs through the squares
//!   with a light dot in the middle turn about one axis (Orientation).
//! - Position: the arrows, and in each axis plane a square outline 0.43 out in
//!   the colour of the axis across it, with a light block at its outer corner,
//!   that moves in that plane.
//! - Scale: axis lines to light end squares (0.9), a triangle through 0.59 of
//!   each axis whose edges carry light bars that scale the two axes they join,
//!   and a centre knob that scales all three.
//! - Rotation: three rings (0.655, full colour all round) with light
//!   arrowheads, axis lines to them, and a dark screen-facing ring on top.
//!
//! Hovering a part draws it in the full axis colour; hovering an arc draws
//! its whole ring. Below 540 points the gizmo shrinks with √(height / 540).
//! Moving, scaling and turning show only the part dragged, magenta guides
//! and AE's readouts. Moving and turning use the toolbar's axis mode (the
//! layer's axes, the comp's, or the view's); scaling always the layer's own.

use bae_anim::EvaluatedLayer;
use bae_anim::glam::{DMat3, DMat4, DVec2, DVec3};
use bae_model::LayerKind;
use bae_render::camera::{Camera, Projection};
use egui::{Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, Vec2, vec2};

use crate::render::{self, View};
use crate::tools::AxisMode;

/// What the gizmo shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Style {
    Universal,
    Arrows,
    Scale,
    Rings,
}

/// A part of the gizmo a press grabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    /// An axis arrow: move along the axis.
    Arrow(usize),
    /// The square in the plane across the axis: move in that plane.
    Plane(usize),
    /// An axis square: scale along the axis.
    Square(usize),
    /// The triangle edge across from the axis: scale the other two.
    Edge(usize),
    /// The centre knob of the Scale gizmo: scale all three.
    Center,
    /// A ring or arc: turn about the axis.
    Ring(usize),
    /// Universal's and Position's centre knob: move with the view.
    Knob,
}

/// Arrow length on screen for comps at least 540 points tall (points).
pub(super) const SIZE: f32 = 115.0;
/// Universal's arcs and squares, as a fraction of the arrow length.
const INNER: f64 = 75.0 / 115.0;
/// The Rotation rings.
const RING: f64 = 0.655;
/// The outer corner of Position's plane squares.
const PLANE: f64 = 0.43;
/// Scale's triangle corners and end squares.
const TRIANGLE: f64 = 0.586;
const SCALE_END: f64 = 0.905;
/// Line width, arrowhead length and half width, dot radius, square side,
/// plane block side, bar thickness, knob radius (points at full size).
const LINE: f32 = 3.0;
const HEAD: f32 = 15.0;
const HEAD_HALF: f32 = 5.75;
const DOT: f32 = 7.5;
const SQUARE: f32 = 8.0;
/// Universal's light blocks are 9 × 9 points at full size (AE 26.2.1).
const UNIVERSAL_SQUARE: f32 = 9.0;
const BLOCK: f32 = 16.0;
const BAR: f32 = 9.0;
const KNOB_RADIUS: f32 = 8.0;
/// How close to a part a press picks it (points).
const PICK: f32 = 6.5;
const COLORS: [Color32; 3] = [
    Color32::from_rgb(0xe5, 0x2d, 0x2d),
    Color32::from_rgb(0x20, 0xbd, 0x02),
    Color32::from_rgb(0x2d, 0x2d, 0xe4),
];
/// Tips, squares, dots, blocks and bars until hovered.
const TINTS: [Color32; 3] = [
    Color32::from_rgb(0xfe, 0x80, 0x80),
    Color32::from_rgb(0xbd, 0xf9, 0x7c),
    Color32::from_rgb(0x7e, 0x7e, 0xfc),
];
const KNOB: Color32 = Color32::from_rgb(0xc7, 0xc6, 0xc7);
const KNOB_HOVER: Color32 = Color32::from_rgb(0x4c, 0x4b, 0x4c);
/// The Rotation gizmo's screen-facing ring.
const VIEW_RING: Color32 = Color32::from_rgb(0x4b, 0x4b, 0x4b);
/// Drag guides.
const MAGENTA: Color32 = Color32::from_rgb(0xff, 0x40, 0xff);
const RING_SEGMENTS: usize = 64;
/// A ring within 10° of edge-on turns by distance along its projected line.
const EDGE_ON: f64 = 0.173_648_177_666_930_33; // sin(10°)

/// Use the full displayed comp height, even when cropped by the viewer.
pub(super) fn screen_size(view: &View) -> f32 {
    let height = view
        .camera
        .map_or(540.0, |(_, size)| size.y as f32 * view.scale);
    SIZE * (height / 540.0).clamp(0.0, 1.0).sqrt()
}

pub(super) struct Gizmo {
    /// The anchor point (comp space); a camera's or light's position.
    pub origin: DVec3,
    /// The gizmo's unit axes (comp space).
    pub axes: [DVec3; 3],
    /// Comp-space length shown [`screen_size`] points long at the anchor.
    length: f64,
    /// [`screen_size`] / [`SIZE`]: the parts drawn in points shrink with it.
    k: f32,
    /// From the anchor toward the viewer (unit): the near half of a ring.
    toward: DVec3,
    /// Cameras and lights have no scale to drag.
    scalable: bool,
}

impl Gizmo {
    /// The gizmo of `l` in `view`: 3D, camera and light layers in front of
    /// the camera.
    pub fn of(l: &EvaluatedLayer, view: &View, mode: AxisMode) -> Option<Gizmo> {
        let scene = matches!(l.kind, LayerKind::Camera | LayerKind::Light);
        if !render::is_3d(l) && !scene {
            return None;
        }
        let (camera, size) = view.camera?;
        // A camera's or light's anchor point is its point of interest.
        let origin = if scene {
            l.world_matrix.w_axis.truncate()
        } else {
            l.world_matrix.transform_point3(l.transform.anchor_point)
        };
        let m = match mode {
            AxisMode::Local => l.world_matrix,
            AxisMode::World => bae_anim::glam::DMat4::IDENTITY,
            AxisMode::View => camera.world,
        };
        let axes = [m.x_axis, m.y_axis, m.z_axis].map(|a| a.truncate().normalize_or_zero());
        let at = camera.project(origin, size)?;
        let depth = camera.view().transform_point3(origin).z;
        let per_pixel = (camera.unproject(at + DVec2::X, depth, size)
            - camera.unproject(at, depth, size))
        .length();
        let points = screen_size(view);
        let length = f64::from(points / view.scale.max(1e-6)) * per_pixel;
        let toward = match camera.projection {
            Projection::Perspective => (camera.position() - origin).normalize_or_zero(),
            Projection::Orthographic { .. } => -camera.direction(),
        };
        Some(Gizmo {
            origin,
            axes,
            length,
            k: points / SIZE,
            toward,
            scalable: !scene,
        })
    }

    /// `origin + v · length` on screen.
    fn at(&self, view: &View, v: DVec3) -> Option<Pos2> {
        view.project(self.origin + v * self.length, true)
    }

    /// Axis `i` as drawn: AE 26 points the arrows along +X, −Y and −Z (up
    /// and toward the viewer on a layer facing the camera).
    pub fn shown(&self, i: usize) -> DVec3 {
        if i == 0 { self.axes[0] } else { -self.axes[i] }
    }

    fn arrow(&self, view: &View, i: usize) -> Option<[Pos2; 2]> {
        Some([self.at(view, DVec3::ZERO)?, self.at(view, self.shown(i))?])
    }

    /// The other two axes as drawn, in order.
    fn plane_axes(&self, i: usize) -> (DVec3, DVec3) {
        (self.shown((i + 1) % 3), self.shown((i + 2) % 3))
    }

    /// Map a plane or a single axis to homogeneous comp pixels. Build
    /// the camera transform once per curve, not once per sample.
    fn projection(&self, view: &View, u: DVec3, v: DVec3) -> Option<DMat3> {
        let (camera, size) = view.camera?;
        let world = DMat4::from_cols(
            u.extend(0.0),
            v.extend(0.0),
            u.cross(v).extend(0.0),
            self.origin.extend(1.0),
        );
        Some(camera.plane_homography(&world, size))
    }

    fn circle(&self, view: &View, i: usize, radius: f64, segments: usize) -> Vec<Pos2> {
        let (u, v) = self.plane_axes(i);
        let Some(h) = self.projection(view, u, v) else {
            return Vec::new();
        };
        let r = radius * self.length;
        let mut points = Vec::with_capacity(segments + 1);
        static DIRECTIONS: std::sync::LazyLock<[(f64, f64); RING_SEGMENTS + 1]> =
            std::sync::LazyLock::new(|| {
                std::array::from_fn(|j| {
                    (j as f64 * (std::f64::consts::TAU / RING_SEGMENTS as f64)).sin_cos()
                })
            });
        for &(sin, cos) in &DIRECTIONS[..=segments] {
            let p = h * DVec3::new(r * cos, r * sin, 1.0);
            if p.z >= bae_render::camera::NEAR {
                points.push(view.to_screen(p.truncate() / p.z));
            }
        }
        points
    }

    /// The whole circle about axis `i`: the Rotation ring, or Universal's
    /// arc completed while hovered or turned.
    fn ring(&self, view: &View, i: usize, style: Style) -> Vec<Pos2> {
        let r = if style == Style::Universal {
            INNER
        } else {
            RING
        };
        self.circle(view, i, r, RING_SEGMENTS)
    }

    /// Universal's quarter arc about axis `i`, between the other two axes.
    fn arc(&self, view: &View, i: usize) -> Vec<Pos2> {
        self.circle(view, i, INNER, RING_SEGMENTS / 4)
    }

    /// The grab dot in the middle of an arc.
    fn dot(&self, view: &View, i: usize) -> Option<Pos2> {
        let (u, v) = self.plane_axes(i);
        self.at(view, (u + v).normalize_or_zero() * INNER)
    }

    /// Where the square of axis `i` is.
    fn square(&self, view: &View, style: Style, i: usize) -> Option<Pos2> {
        let along = if style == Style::Universal {
            INNER
        } else {
            SCALE_END
        };
        self.at(view, self.shown(i) * along)
    }

    /// The move-in-a-plane square across axis `i` (Position), from the
    /// origin to its outer corner.
    fn plane(&self, view: &View, i: usize) -> Option<[Pos2; 4]> {
        let (u, v) = self.plane_axes(i);
        Some([
            self.at(view, DVec3::ZERO)?,
            self.at(view, u * PLANE)?,
            self.at(view, (u + v) * PLANE)?,
            self.at(view, v * PLANE)?,
        ])
    }

    /// The light block in the outer corner of plane `i`.
    fn block(&self, view: &View, i: usize) -> Option<[Pos2; 4]> {
        let (u, v) = self.plane_axes(i);
        let b = PLANE - f64::from(BLOCK / SIZE);
        Some([
            self.at(view, (u + v) * b)?,
            self.at(view, u * PLANE + v * b)?,
            self.at(view, (u + v) * PLANE)?,
            self.at(view, u * b + v * PLANE)?,
        ])
    }

    /// The triangle edge across from axis `i` (Scale).
    fn triangle_edge(&self, view: &View, i: usize) -> Option<[Pos2; 2]> {
        let (u, v) = self.plane_axes(i);
        Some([self.at(view, u * TRIANGLE)?, self.at(view, v * TRIANGLE)?])
    }

    /// The bar on the triangle edge across from axis `i`: the middle half.
    fn edge(&self, view: &View, i: usize) -> Option<[Pos2; 2]> {
        let (u, v) = self.plane_axes(i);
        let (a, b) = (u * TRIANGLE, v * TRIANGLE);
        Some([
            self.at(view, a + (b - a) * 0.25)?,
            self.at(view, a + (b - a) * 0.75)?,
        ])
    }

    /// A tinted element: the axis colour when hovered or dragged.
    fn fill(i: usize, on: bool) -> Color32 {
        if on { COLORS[i] } else { TINTS[i] }
    }

    /// `active`: the part hovered or dragged.
    pub fn paint(&self, painter: &Painter, view: &View, style: Style, active: Option<Part>) {
        let k = self.k;
        let stroke = |i: usize| Stroke::new(LINE * k, COLORS[i]);
        match style {
            Style::Rings => {
                self.knob(painter, view, false);
                for i in 0..3 {
                    if let Some(p) = self.at(view, self.shown(i) * RING)
                        && let Some(c) = self.at(view, DVec3::ZERO)
                    {
                        painter.line_segment([c, p], stroke(i));
                    }
                }
                for i in 0..3 {
                    let ring = self.ring(view, i, style);
                    painter.add(Shape::line(ring, stroke(i)));
                    self.ring_arrowhead(painter, view, i, active == Some(Part::Ring(i)));
                }
                if let Some(c) = self.at(view, DVec3::ZERO) {
                    let r = RING as f32 * screen_size(view);
                    painter.circle_stroke(c, r, Stroke::new(2.5 * k, VIEW_RING));
                }
            }
            Style::Universal => {
                for i in 0..3 {
                    if self.shown(i).dot(self.toward).abs() < 1.0 - 1e-8 {
                        self.paint_arrow(painter, view, i, active == Some(Part::Arrow(i)));
                    }
                }
                for i in 0..3 {
                    // The quarter arcs are drawn whole, also edge-on and
                    // where they bend away from the viewer.
                    let arc = self.arc(view, i);
                    painter.add(Shape::line(arc, stroke(i)));
                }
                for i in 0..3 {
                    if self.shown(i).dot(self.toward).abs() < 1.0 - 1e-8
                        && let Some(c) = self.square(view, style, i)
                    {
                        let on = active == Some(Part::Square(i));
                        let r = Rect::from_center_size(c, Vec2::splat(UNIVERSAL_SQUARE * k));
                        painter.rect_filled(r, 0.0, Self::fill(i, on));
                    }
                }
                self.knob(painter, view, active == Some(Part::Knob));
                if let Some(i) = (0..3).find(|&i| self.end_on(i)) {
                    self.paint_arrow(painter, view, i, active == Some(Part::Arrow(i)));
                }
                if let Some(Part::Ring(i)) = active {
                    let ring = self.ring(view, i, style);
                    painter.add(Shape::line(ring, stroke(i)));
                }
                for i in 0..3 {
                    if let Some(d) = self.dot(view, i) {
                        let on = active == Some(Part::Ring(i));
                        painter.circle_filled(d, DOT * k, Self::fill(i, on));
                    }
                }
            }
            Style::Arrows => {
                self.knob(painter, view, active == Some(Part::Knob));
                for i in 0..3 {
                    if let Some([_, a, c, b]) = self.plane(view, i) {
                        painter.line_segment([a, c], stroke(i));
                        painter.line_segment([b, c], stroke(i));
                    }
                }
                for i in 0..3 {
                    self.paint_arrow(painter, view, i, active == Some(Part::Arrow(i)));
                }
                for i in 0..3 {
                    if let Some(q) = self.block(view, i) {
                        let on = active == Some(Part::Plane(i));
                        painter.add(Shape::convex_polygon(
                            q.to_vec(),
                            Self::fill(i, on),
                            Stroke::NONE,
                        ));
                    }
                }
            }
            Style::Scale => {
                self.knob(painter, view, active == Some(Part::Center));
                for i in 0..3 {
                    if let Some(e) = self.triangle_edge(view, i) {
                        painter.line_segment(e, stroke(i));
                    }
                }
                for i in 0..3 {
                    if let Some([a, b]) = self.arrow(view, i) {
                        let end = a + (b - a) * SCALE_END as f32;
                        painter.line_segment([a, end], stroke(i));
                    }
                }
                for i in 0..3 {
                    if let Some([a, b]) = self.edge(view, i) {
                        bar(
                            painter,
                            a,
                            b,
                            BAR * k,
                            Self::fill(i, active == Some(Part::Edge(i))),
                        );
                    }
                    if let Some(c) = self.square(view, style, i) {
                        let on = active == Some(Part::Square(i));
                        let r = Rect::from_center_size(c, Vec2::splat(SQUARE * k));
                        painter.rect_filled(r, 0.0, Self::fill(i, on));
                    }
                }
            }
        }
    }

    /// Project the tip and base separately. A cone facing the viewer has a
    /// nearly circular base, which can hide the tip entirely.
    fn cone(&self, view: &View, i: usize) -> Option<Cone> {
        let axis = self.shown(i);
        let h = self.projection(view, axis, DVec3::ZERO)?;
        let origin = h.z_axis;
        let tip = origin + h.x_axis * self.length;
        let base = origin + h.x_axis * (self.length * f64::from(1.0 - HEAD / SIZE));
        if tip.z < bae_render::camera::NEAR || base.z < bae_render::camera::NEAR {
            return None;
        }
        let project = |p: DVec3| view.to_screen(p.truncate() / p.z);
        Some(Cone {
            start: project(origin),
            base: project(base),
            tip: project(tip),
            radius: HEAD_HALF * self.k * (origin.z / base.z) as f32,
            facing: axis.dot(self.toward).abs() as f32,
        })
    }

    fn paint_arrow(&self, painter: &Painter, view: &View, i: usize, on: bool) {
        let Some(cone) = self.cone(view, i) else {
            return;
        };
        let color = Self::fill(i, on);
        painter.line_segment(
            [cone.start, cone.base],
            Stroke::new(LINE * self.k, COLORS[i]),
        );
        if cone.round() {
            painter.circle_filled(cone.base, cone.radius, color);
        } else {
            painter.add(Shape::convex_polygon(cone.outline(), color, Stroke::NONE));
        }
    }

    /// The light arrowhead on ring `i`, pointing the way a positive turn goes.
    fn ring_arrowhead(&self, painter: &Painter, view: &View, i: usize, on: bool) {
        let (u, v) = (self.axes[(i + 1) % 3], self.axes[(i + 2) % 3]);
        let t = std::f64::consts::FRAC_PI_4;
        let (Some(p), Some(q)) = (
            self.at(view, (u * t.cos() + v * t.sin()) * RING),
            self.at(view, (u * (t + 0.15).cos() + v * (t + 0.15).sin()) * RING),
        ) else {
            return;
        };
        let d = (q - p).normalized();
        if !d.is_finite() || (q - p).length() < 0.5 {
            return;
        }
        let n = vec2(-d.y, d.x);
        let k = self.k;
        painter.add(Shape::convex_polygon(
            vec![p + d * 11.0 * k, p + n * 5.0 * k, p - n * 5.0 * k],
            Self::fill(i, on),
            Stroke::NONE,
        ));
    }

    fn knob(&self, painter: &Painter, view: &View, on: bool) {
        if let Some(c) = self.at(view, DVec3::ZERO) {
            let color = if on { KNOB_HOVER } else { KNOB };
            center_mark(painter, c);
            painter.circle_filled(c, KNOB_RADIUS * self.k, color);
        }
    }

    /// While ring `axis` turns: only that whole ring, magenta lines from the
    /// centre to where the turn started and where it is now (on the ring),
    /// Universal's dot moved along, and the angle turned below the centre.
    pub fn paint_turn(
        &self,
        painter: &Painter,
        view: &View,
        style: Style,
        axis: usize,
        pointer: [Pos2; 2],
        turned: f64,
    ) {
        let ring = self.ring(view, axis, style);
        let stroke = Stroke::new(LINE * self.k, COLORS[axis]);
        let Some(c) = self.at(view, DVec3::ZERO) else {
            return;
        };
        // The ring point in the pointer's direction from the centre.
        let on_ring = |p: Pos2| {
            let d = (p - c).normalized();
            let score = |q: Pos2| {
                let v = q - c;
                if self.edge_on(axis) {
                    v.dot(d)
                } else {
                    v.normalized().dot(d)
                }
            };
            ring.iter()
                .copied()
                .max_by(|a, b| score(*a).total_cmp(&score(*b)))
        };
        let ends = pointer.map(on_ring);
        let guide = Stroke::new(1.5, MAGENTA);
        for q in ends.into_iter().flatten() {
            painter.line_segment([c, q], guide);
        }
        painter.add(Shape::line(ring, stroke));
        if style == Style::Universal
            && let Some(q) = ends[1]
        {
            painter.circle_filled(q, DOT * self.k, COLORS[axis]);
        }
        center_mark(painter, c);
        label(
            painter,
            c + vec2(9.0, 10.0),
            &format!("{turned:.1}°"),
            false,
        );
    }
}

/// The three projected axes at the original anchor, including the
/// foreshortening of a tilted layer.
fn move_guides(painter: &Painter, gizmo: &Gizmo, view: &View, from: Pos2, now: Pos2) {
    let guide = Stroke::new(1.5, MAGENTA);
    painter.line_segment([from, now], guide);
    for axis in gizmo.axes {
        if let Some(tip) = gizmo.at(view, axis * 0.295) {
            let d = tip - now;
            painter.line_segment([from - d, from + d], guide);
        }
    }
}

/// While an arrow or plane drags: that arrow (or plane) at the new place, a
/// magenta line from a star where the anchor was to the anchor now, the
/// distance above the star and the new position by the anchor (AE 26.2).
pub(super) fn paint_move(
    painter: &Painter,
    gizmo: &Gizmo,
    view: &View,
    part: Part,
    from: Pos2,
    distance: f64,
    position: DVec3,
) {
    match part {
        Part::Plane(i) => {
            if let Some([_, a, c, b]) = gizmo.plane(view, i) {
                let stroke = Stroke::new(LINE * gizmo.k, COLORS[i]);
                painter.line_segment([a, c], stroke);
                painter.line_segment([b, c], stroke);
            }
            if let Some(q) = gizmo.block(view, i) {
                painter.add(Shape::convex_polygon(q.to_vec(), COLORS[i], Stroke::NONE));
            }
        }
        Part::Arrow(i) => gizmo.paint_arrow(painter, view, i, true),
        _ => {}
    }
    let Some(now) = gizmo.at(view, DVec3::ZERO) else {
        return;
    };
    move_guides(painter, gizmo, view, from, now);
    center_mark(painter, now);
    label(
        painter,
        from + (now - from) * 0.5 + vec2(5.0, -29.0),
        &format!("{distance:.1}"),
        false,
    );
    let text = format!(
        "X: {:.1}\nY: {:.1}\nZ: {:.1}",
        position.x, position.y, position.z
    );
    label(painter, now + vec2(16.0, 18.0), &text, true);
}

/// While the knob drags the layer with the view (AE 26.2): a magenta star
/// where it was, the knob (dark) where it is, and the new position in a dark
/// box beside it.
pub(super) fn paint_knob_move(
    painter: &Painter,
    gizmo: &Gizmo,
    view: &View,
    from: Pos2,
    position: DVec3,
) {
    if let Some(c) = gizmo.at(view, DVec3::ZERO) {
        move_guides(painter, gizmo, view, from, c);
        gizmo.knob(painter, view, true);
        let text = format!(
            "X: {:.1}\nY: {:.1}\nZ: {:.1}",
            position.x, position.y, position.z
        );
        label(painter, c + vec2(14.0, 14.0), &text, true);
    }
}

/// While a square, bar or the knob scales: a magenta line from the centre to
/// the pointer with the square left where it was, the factor by the pointer
/// and the new Scale in a dark box above left of the centre (AE 26.2).
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_scale(
    painter: &Painter,
    gizmo: &Gizmo,
    view: &View,
    style: Style,
    part: Part,
    pointer: Pos2,
    factor: f64,
    scale: DVec3,
) {
    let Some(c) = gizmo.at(view, DVec3::ZERO) else {
        return;
    };
    let axes: Vec<usize> = match part {
        Part::Square(i) => vec![i],
        Part::Edge(i) => vec![(i + 1) % 3, (i + 2) % 3],
        _ => vec![0, 1, 2],
    };
    painter.line_segment([c, pointer], Stroke::new(1.5, MAGENTA));
    if let Part::Square(i) = part
        && let Some(q) = gizmo.square(view, style, i)
    {
        let r = Rect::from_center_size(q, Vec2::splat(square_side(style) * gizmo.k));
        painter.rect_filled(r, 0.0, COLORS[i]);
    }
    const NAMES: [&str; 3] = ["X", "Y", "Z"];
    let join =
        |f: &dyn Fn(usize) -> String| axes.iter().map(|&i| f(i)).collect::<Vec<_>>().join("  ");
    let factors = join(&|i| format!("{}: {factor:.1}x", NAMES[i]));
    label(painter, pointer + vec2(9.0, 5.0), &factors, false);
    center_mark(painter, c);
    let values = join(&|i| format!("{}: {:.1}%", NAMES[i], scale[i]));
    let w = painter
        .layout_no_wrap(values.clone(), FontId::proportional(12.0), Color32::WHITE)
        .size()
        .x;
    label(painter, c + vec2(-23.0 - w - 12.0, -34.0), &values, true);
}

/// The anchor while dragging: a small light circle with a cross.
fn center_mark(painter: &Painter, c: Pos2) {
    let s = Stroke::new(1.0, Color32::from_rgb(0xff, 0xc8, 0xd8));
    painter.circle_stroke(c, 5.0, s);
    painter.line_segment([c - vec2(9.0, 0.0), c + vec2(9.0, 0.0)], s);
    painter.line_segment([c - vec2(0.0, 9.0), c + vec2(0.0, 9.0)], s);
}

/// AE's readout: black text in a white rounded box (`dark`: white on black).
fn label(painter: &Painter, at: Pos2, text: &str, dark: bool) {
    let (fg, bg) = if dark {
        (Color32::WHITE, Color32::from_rgb(0x1e, 0x1e, 0x1e))
    } else {
        (Color32::BLACK, Color32::from_rgb(0xf0, 0xf0, 0xf0))
    };
    let galley = painter.layout_no_wrap(text.to_owned(), FontId::proportional(12.0), fg);
    let rect = Rect::from_min_size(at, galley.size() + vec2(12.0, 8.0));
    painter.rect_filled(rect, 4.0, bg);
    painter.galley(rect.min + vec2(6.0, 4.0), galley, fg);
}

/// A thick bar with pointed ends (Scale's edge handles).
fn bar(painter: &Painter, a: Pos2, b: Pos2, width: f32, color: Color32) {
    let d = (b - a).normalized();
    if !d.is_finite() {
        return;
    }
    let n = vec2(-d.y, d.x) * width * 0.5;
    let tip = d * width * 0.5;
    painter.add(Shape::convex_polygon(
        vec![a - tip, a + n, b + n, b + tip, b - n, a - n],
        color,
        Stroke::NONE,
    ));
}

impl Gizmo {
    fn edge_on(&self, i: usize) -> bool {
        self.axes[i].dot(self.toward).abs() < EDGE_ON
    }

    /// A tip directly in front of the centre takes a depth drag. A tip
    /// behind the centre is occluded by the knob.
    pub fn end_on(&self, i: usize) -> bool {
        self.shown(i).dot(self.toward) > 1.0 - 1e-8
    }

    /// Whether axis `i` is long enough on screen to grab (not pointing at
    /// the viewer).
    fn grabbable(&self, view: &View, i: usize) -> bool {
        self.arrow(view, i)
            .is_some_and(|[a, b]| a.distance(b) >= 2.0 * PICK)
    }

    /// Measure from the drawn outlines. Negative distances are inside the
    /// handle. A collapsed arc covers the coincident shaft and square centre.
    pub fn hit(&self, view: &View, pos: Pos2, style: Style) -> Option<Part> {
        if style == Style::Scale && !self.scalable {
            return None;
        }
        let k = self.k;
        let half = LINE * k * 0.5;
        let mut on_edge = false;
        let mut best = None;
        let mut distance = PICK;
        let mut consider = |part, d: f32| {
            if d <= PICK && (best.is_none() || d < distance - 1e-4) {
                best = Some(part);
                distance = d;
            }
        };
        if style != Style::Rings {
            let c = self.at(view, DVec3::ZERO)?;
            if matches!(style, Style::Universal | Style::Arrows)
                && let Some(i) = (0..3).find(|&i| self.end_on(i))
                && let Some(cone) = self.cone(view, i)
                && c.distance(pos) <= cone.radius
            {
                return Some(Part::Arrow(i));
            }
            consider(
                if style == Style::Scale {
                    Part::Center
                } else {
                    Part::Knob
                },
                c.distance(pos) - KNOB_RADIUS * k,
            );
        }
        if matches!(style, Style::Universal | Style::Rings) {
            for i in 0..3 {
                let curve = if style == Style::Universal {
                    if let Some(dot) = self.dot(view, i) {
                        consider(Part::Ring(i), dot.distance(pos) - DOT * k);
                    }
                    self.arc(view, i)
                } else {
                    self.ring(view, i, style)
                };
                let d = curve
                    .windows(2)
                    .map(|p| segment_distance(pos, p[0], p[1]))
                    .fold(f32::INFINITY, f32::min);
                on_edge |= self.edge_on(i) && d <= half;
                consider(Part::Ring(i), d - half);
            }
        }
        if style == Style::Rings {
            return best;
        }
        for i in 0..3 {
            if style == Style::Scale
                && let Some([a, b]) = self.edge(view, i)
            {
                consider(Part::Edge(i), segment_distance(pos, a, b) - BAR * k * 0.5);
            }
            if on_edge || !self.grabbable(view, i) {
                continue;
            }
            if self.scalable
                && matches!(style, Style::Universal | Style::Scale)
                && let Some(c) = self.square(view, style, i)
            {
                let d = (pos - c).abs() - Vec2::splat(square_side(style) * k * 0.5);
                let edge = d.max(Vec2::ZERO).length() + d.x.max(d.y).min(0.0);
                consider(Part::Square(i), edge);
            }
            if style == Style::Scale {
                if let Some([a, b]) = self.arrow(view, i) {
                    consider(
                        Part::Square(i),
                        segment_distance(pos, a, a + (b - a) * SCALE_END as f32) - half,
                    );
                }
            } else if let Some(cone) = self.cone(view, i) {
                consider(Part::Arrow(i), cone.distance(pos, half));
            }
        }
        if style == Style::Arrows && best.is_none() {
            return (0..3)
                .find(|&i| {
                    !self.edge_on(i)
                        && self
                            .plane(view, i)
                            .is_some_and(|q| render::quad_contains(&q, pos))
                })
                .map(Part::Plane);
        }
        best
    }
}

fn square_side(style: Style) -> f32 {
    if style == Style::Universal {
        UNIVERSAL_SQUARE
    } else {
        SQUARE
    }
}

struct Cone {
    start: Pos2,
    base: Pos2,
    tip: Pos2,
    radius: f32,
    facing: f32,
}

impl Cone {
    fn round(&self) -> bool {
        self.tip.distance(self.base) <= self.radius * self.facing
    }

    /// The visible rim between the two tangents from the tip.
    fn outline(&self) -> Vec<Pos2> {
        let d = self.tip - self.base;
        let along = d.normalized();
        let across = vec2(-along.y, along.x);
        let minor = self.radius * self.facing;
        if minor < 0.25 {
            return vec![
                self.tip,
                self.base + across * self.radius,
                self.base - across * self.radius,
            ];
        }
        let angle = (minor / d.length()).clamp(0.0, 1.0).acos();
        let mut points = Vec::with_capacity(14);
        points.push(self.tip);
        let mut unit = Vec2::angled(angle);
        let step = egui::emath::Rot2::from_angle((std::f32::consts::TAU - 2.0 * angle) / 12.0);
        for _ in 0..=12 {
            points.push(self.base + along * (minor * unit.x) + across * (self.radius * unit.y));
            unit = step * unit;
        }
        points
    }

    fn distance(&self, p: Pos2, half: f32) -> f32 {
        let shaft = segment_distance(p, self.start, self.base) - half;
        if self.round() {
            return shaft.min(p.distance(self.base) - self.radius);
        }
        if p.distance(self.base) > self.tip.distance(self.base) + self.radius + PICK {
            return shaft;
        }
        let shape = self.outline();
        let mut prev = self.tip;
        let mut distance = f32::INFINITY;
        let mut inside = true;
        for q in shape.into_iter().skip(1).chain([self.tip]) {
            inside &= (q - prev).rot90().dot(p - prev) <= 0.0;
            distance = distance.min(segment_distance(p, prev, q));
            prev = q;
        }
        shaft.min(if inside { 0.0 } else { distance })
    }
}

pub(super) fn segment_distance(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

/// The pointer's ray through comp pixel `p`: origin and unit direction.
pub(super) fn ray(camera: &Camera, size: DVec2, p: DVec2) -> (DVec3, DVec3) {
    match camera.projection {
        Projection::Perspective => {
            let eye = camera.position();
            (eye, (camera.unproject(p, 1.0, size) - eye).normalize())
        }
        Projection::Orthographic { .. } => (camera.unproject(p, 0.0, size), camera.direction()),
    }
}

/// Where along the line `origin + dir · t` the pointer at comp pixel `p` is:
/// the point closest to its ray (`None` when the line points along the ray).
pub(super) fn along(
    camera: &Camera,
    size: DVec2,
    p: DVec2,
    origin: DVec3,
    dir: DVec3,
) -> Option<f64> {
    let (o, r) = ray(camera, size, p);
    let w = origin - o;
    let (a, b, c) = (dir.dot(dir), dir.dot(r), r.dot(r));
    let den = a * c - b * b;
    (den.abs() > 1e-9 * a * c).then(|| (b * r.dot(w) - c * dir.dot(w)) / den)
}

/// For a scale handle AE projects the pointer onto the axis in the image
/// first. The closest point between two 3D rays drifts when a drag crosses
/// the anchor and ends far off the projected line.
pub(crate) struct ScaleAxis {
    centre: DVec2,
    along: DVec2,
    depth: f64,
}

impl ScaleAxis {
    pub(super) fn of(g: &Gizmo, view: &View, dir: DVec3) -> Option<Self> {
        // Only the first coordinate of the plane is needed for a line.
        let h = g.projection(view, dir, DVec3::ZERO)?;
        let (a, d) = (h.z_axis, h.x_axis);
        let centre = a.truncate() / a.z;
        let axis = d.truncate() - centre * d.z;
        (axis.length_squared() > 1e-12).then(|| Self {
            centre,
            along: axis / axis.length_squared(),
            depth: d.z,
        })
    }

    /// The signed line coordinate divided by the anchor depth. This
    /// constant cancels in the ratio of the two pointer positions.
    pub(super) fn at(&self, p: DVec2) -> Option<f64> {
        let offset = (p - self.centre).dot(self.along);
        let den = 1.0 - offset * self.depth;
        (den.abs() > 1e-12).then(|| offset / den)
    }
}

/// Where the pointer at comp pixel `p` meets the plane through `origin`
/// across `normal` (`None` when the plane is edge-on).
pub(super) fn on_plane(
    camera: &Camera,
    size: DVec2,
    p: DVec2,
    origin: DVec3,
    normal: DVec3,
) -> Option<DVec3> {
    let (o, r) = ray(camera, size, p);
    let den = r.dot(normal);
    (den.abs() > 1e-6).then(|| o + r * ((origin - o).dot(normal) / den))
}

/// Frozen on press, so the preview's own changing transform cannot
/// change how far the pointer has turned.
#[derive(Clone, Debug)]
pub(crate) enum Turn {
    Line(DVec2),
    Plane(DMat3),
}

impl Turn {
    pub(super) fn of(g: &Gizmo, view: &View, axis: usize) -> Option<Self> {
        if g.edge_on(axis) {
            let tangent = g.axes[axis].cross(g.toward).try_normalize()?;
            let d = (g.at(view, tangent)? - g.at(view, DVec3::ZERO)?).normalized();
            let degrees = view.scale * 360.0 / (300.0 * g.k);
            let along =
                DVec2::new(f64::from(d.x * view.aspect), f64::from(d.y)) * f64::from(degrees);
            return (along.is_finite() && along != DVec2::ZERO).then_some(Self::Line(along));
        }
        // As with the edge-on tangent, measure a right-handed world turn
        // even when a reflected basis reverses the order of the two axes.
        let u = g.axes[(axis + 1) % 3];
        let v = g.axes[(axis + 2) % 3];
        let sense = u.cross(v).dot(g.axes[axis]).signum();
        let h = g.projection(view, u, v * sense)?;
        (h.determinant().abs() > 1e-12).then(|| Self::Plane(h.inverse()))
    }

    pub(super) fn degrees(&self, from: DVec2, to: DVec2, last: f64) -> Option<f64> {
        match self {
            Self::Line(along) => Some((to - from).dot(*along)),
            Self::Plane(inverse) => {
                let angle = |p: DVec2| {
                    let q = *inverse * p.extend(1.0);
                    (q.z > 0.0 && q.truncate().length_squared() > 1e-24)
                        .then(|| q.y.atan2(q.x).to_degrees())
                };
                let delta = angle(to)? - angle(from)?;
                Some(delta + ((last - delta) / 360.0).round() * 360.0)
            }
        }
    }
}

#[cfg(test)]
mod tests;
