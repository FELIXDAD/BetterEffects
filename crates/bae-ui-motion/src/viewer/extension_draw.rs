//! Shared screen-space marks for replacement tools and viewer guides.
//! Projection is in physical pixels. Egui converts to points only for painting.

use super::overlay;
use crate::render::View;
use bae_anim::glam::{DMat3, DMat4, DVec2, DVec3, DVec4};
use bae_script::tool::{Kind, Mark};
use egui::{Color32, Painter, Pos2, Rect, Stroke, pos2};

pub(super) fn screen(view: &View, ppp: f32) -> DMat3 {
    DMat3::from_cols(
        DVec3::X * f64::from(view.scale * view.aspect * ppp),
        DVec3::Y * f64::from(view.scale * ppp),
        DVec3::new(
            f64::from(view.origin.x * ppp),
            f64::from(view.origin.y * ppp),
            1.0,
        ),
    )
}

pub(super) fn plane(m: DMat4) -> DMat3 {
    let xyw = |v: DVec4| DVec3::new(v.x, v.y, v.w);
    DMat3::from_cols(xyw(m.x_axis), xyw(m.y_axis), xyw(m.w_axis))
}

pub(super) fn project(m: DMat3, p: DVec2) -> DVec2 {
    let q = m * p.extend(1.0);
    q.truncate() / q.z
}

pub(super) fn hit(marks: &[Mark], m: DMat3, mouse: DVec2, ppp: f32) -> Option<&str> {
    marks
        .iter()
        .rev()
        .find(|mark| {
            let delta = project(m, mark.points[0].into()) - mouse;
            let radius =
                f64::from((mark.size.unwrap_or(8.0) * 0.5).max(overlay::VERTEX_PICK * ppp));
            match mark.kind {
                Kind::Square => delta.abs().max_element() <= radius,
                Kind::Point | Kind::Circle => delta.length_squared() <= radius * radius,
                _ => false,
            }
        })
        .and_then(|mark| mark.id.as_deref())
}

pub(super) fn paint(p: &Painter, marks: &[Mark], m: DMat3, color: Color32) {
    let ppp = p.ctx().pixels_per_point();
    for mark in marks {
        let mut points = [Pos2::ZERO; 4];
        for (out, at) in points.iter_mut().zip(&mark.points) {
            let at = project(m, DVec2::from(*at)).as_vec2() / ppp;
            *out = pos2(at.x, at.y);
        }
        if points
            .iter()
            .any(|pt| !pt.is_finite() || pt.x.abs() > 1e7 || pt.y.abs() > 1e7)
        {
            continue;
        }
        let [a, b, _, _] = points;
        let size = mark.size.unwrap_or(8.0) / ppp;
        let stroke = Stroke::new(mark.size.map_or(1.0, |s| s / ppp), color);
        match mark.kind {
            Kind::Line => {
                p.line_segment([a, b], stroke);
            }
            Kind::Bezier => {
                p.add(egui::epaint::CubicBezierShape::from_points_stroke(
                    points,
                    false,
                    Color32::TRANSPARENT,
                    stroke,
                ));
            }
            Kind::Point => overlay::handle_dot(p, a, size * 0.5, color),
            Kind::Square => {
                overlay::handle_square(p, Rect::from_center_size(a, egui::Vec2::splat(size)), color)
            }
            Kind::Circle => {
                p.circle_stroke(
                    a,
                    size * 0.5,
                    Stroke::new(3.0, overlay::handle_edge().color),
                );
                p.circle_stroke(a, size * 0.5, Stroke::new(1.5, color));
            }
            Kind::Text => {
                let mut font = bae_ui::theme::body();
                if mark.size.is_some() {
                    font.size = size;
                }
                p.text(
                    a,
                    egui::Align2::LEFT_CENTER,
                    mark.text.as_deref().unwrap_or_default(),
                    font,
                    color,
                );
            }
        }
    }
}

pub(super) fn guides(
    resources: &bae_app::Resources,
    painter: &Painter,
    frame: Rect,
    color: Color32,
) {
    let ppp = f64::from(painter.ctx().pixels_per_point());
    let m = DMat3::from_cols(
        DVec3::X * (f64::from(frame.width()) * ppp),
        DVec3::Y * (f64::from(frame.height()) * ppp),
        DVec3::new(
            f64::from(frame.left()) * ppp,
            f64::from(frame.top()) * ppp,
            1.0,
        ),
    );
    let tools = crate::tools::shared(resources);
    let list = tools.lock();
    let mut shown = false;
    for (_, guide) in &list.extensions.guides {
        if guide.enabled {
            paint(painter, &guide.draw, m, color);
            shown = true;
        }
    }
    if !shown {
        // The last checked guide was removed or its package was disabled.
        drop(list);
        crate::common::session(resources)
            .lock()
            .view_options
            .extension_guides = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn viewer_tool_hits_the_last_handle_in_physical_pixels() {
        let m = DMat3::from_cols_array(&[4., 2., 0.01, -1., 3., 0., 42., 40., 1.]);
        let at = DVec2::new(25., 40.);
        let pixel = project(m, at);
        assert!(project(m.inverse(), pixel).distance(at) < 1e-8);
        let marks: Vec<Mark> = serde_json::from_value(serde_json::json!([
            {"kind":"square","id":"back","points":[[25,40]]},
            {"kind":"point","id":"front","points":[[25,40]]}
        ]))
        .unwrap();
        assert_eq!(hit(&marks, m, pixel + DVec2::X * 9., 2.), Some("front"));
        assert_eq!(hit(&marks, m, pixel + DVec2::splat(9.), 2.), Some("back"));
        assert_eq!(hit(&marks, m, pixel + DVec2::X * 11., 2.), None);
    }
}
