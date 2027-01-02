//! Measure the painted controls in physical pixels, after the same origin
//! snapping as epaint. A font's line box includes leading above and below.

use super::*;
use bae_ui::{dock::panel_areas, tr};
use egui::{Shape, vec2};
use egui_kittest::kittest::Queryable as _;

#[derive(Default)]
struct Strip {
    labels: usize,
    icons: usize,
    boxes: usize,
    error: [f32; 3],
}

impl Strip {
    fn measure(&mut self, shape: &Shape, area: Rect, scale: f32) {
        let (kind, center, pixel_y) = match shape {
            Shape::Vec(shapes) => {
                for child in shapes {
                    self.measure(child, area, scale);
                }
                return;
            }
            Shape::Text(t) if t.galley.mesh_bounds.is_positive() => {
                let center = t.pos + t.galley.mesh_bounds.center().to_vec2();
                (
                    0,
                    center,
                    (t.pos.y * scale).round() + t.galley.mesh_bounds.center().y * scale,
                )
            }
            // Each icon layer is a pixel-aligned atlas quad.
            Shape::Mesh(m) if m.vertices.len() == 4 => {
                let center = m.calc_bounds().center();
                (1, center, center.y * scale)
            }
            // Fields, selected tool wells and checkboxes, excluding dividers and underlines.
            Shape::Rect(r)
                if (10.0..=32.0).contains(&r.rect.height())
                    && (10.0..=290.0).contains(&r.rect.width()) =>
            {
                (
                    2,
                    r.rect.center(),
                    (r.rect.top() * scale).round() * 0.5 + (r.rect.bottom() * scale).round() * 0.5,
                )
            }
            _ => return,
        };
        if area.contains(center) {
            if (pixel_y - area.center().y * scale).abs() > 0.501 {
                let text = if let Shape::Text(t) = shape {
                    t.galley.text()
                } else {
                    ""
                };
                eprintln!(
                    "Control {kind} {text:?} at {center:?}: {pixel_y} px, expected {} px",
                    area.center().y * scale
                );
            }
            match kind {
                0 => self.labels += 1,
                1 => self.icons += 1,
                _ => self.boxes += 1,
            }
            self.error[kind] = self.error[kind].max((pixel_y - area.center().y * scale).abs());
        }
    }
}

#[test]
fn control_strips_share_one_center_line() {
    const TEST: &str = "acceptance::control_centers::control_strips_share_one_center_line";
    if !in_child(TEST, &[("BAE_LANG", "en")]) {
        in_child(TEST, &[("BAE_LANG", "zh")]);
        return;
    }
    crate::i18n::init_from_env();
    let mut failures = Vec::new();
    for skin in ["adobe", "bae-slate"] {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let gui = Gui::new();
            bae_ui::theme::set_skin(Some(bae_ui::skin::preset(skin).unwrap().clone()));
            let mut h = gui_scaled(gui, vec2(2560., 1440.), scale);
            comp_with(&mut h, &[]);
            to_front(&mut h, "preview");
            assert_eq!(h.ctx.pixels_per_point(), scale);
            assert_eq!(
                bae_ui::theme::skin_style()
                    .parts
                    .control_height
                    .unwrap_or(18.),
                if skin == "adobe" { 18. } else { 25. }
            );
            let button = |label: &str| h.get_by_label(tr(label)).rect().center();
            let fit = find_anchor(&h, FITTED).unwrap().center();
            let viewer = panel_areas(&h.ctx)
                .into_iter()
                .find(|a| a.rect.contains(fit))
                .unwrap()
                .rect;
            let first = button("First Frame");
            let graph = button("Graph Editor");
            let footer = button("Expand or Collapse the Layer Switches pane");
            let width = h.ctx.content_rect().width();
            let mut check = |name, x, y, w, min: [usize; 3]| {
                let area = Rect::from_center_size(egui::pos2(x, y), vec2(w, 14.));
                let mut strip = Strip::default();
                for s in &h.output().shapes {
                    if s.clip_rect.intersects(area) {
                        strip.measure(&s.shape, area, scale);
                    }
                }
                let count = [strip.labels, strip.icons, strip.boxes];
                let error = strip.error;
                eprintln!("STRIP019 {skin} {scale} {name} {count:?} {error:?}");
                if count.iter().zip(min).any(|(&n, m)| n < m) || error.iter().any(|e| *e > 0.501) {
                    failures.push(format!(
                        "{skin} {scale} {name}: {count:?}, max error (text/icon/box) {error:?} px"
                    ));
                }
            };
            check(
                "viewer",
                viewer.center().x,
                viewer.bottom() - 13.5,
                viewer.width(),
                [5, 10, 3],
            );
            check("timeline", width / 2., footer.y, width, [2, 6, 1]);
            let right = graph.x + 10.;
            let left = footer.x + 85.;
            check(
                "switches",
                (left + right) * 0.5,
                graph.y,
                right - left,
                [0, 8, 1],
            );
            check(
                "toolbar",
                width / 2.,
                button("Home Screen").y,
                width,
                [2, 15, 1],
            );
            check("preview", first.x + 48., first.y, 114., [0, 5, 0]);
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
