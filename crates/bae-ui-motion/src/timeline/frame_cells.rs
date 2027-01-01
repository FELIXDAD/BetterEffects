//! The time graph's cells and the Graph Editor's vertical rules share the
//! composition clock. Only labels take the display offset into account.

use super::*;

// Gray tokens before the shell remaps them. Light needs a lighter ground
// as well as a lighter current frame, or the two end up just one step apart.
fn cell_grays(appearance: theme::Appearance) -> [Color32; 4] {
    match appearance {
        theme::Appearance::Light => [8, 13, 18, 39],
        _ => [color::TIMELINE_BG.r(), 48, 44, 77],
    }
    .map(Color32::from_gray)
}

impl TimeAxis {
    pub(crate) fn for_track(track: Rect, duration: Time) -> Self {
        Self {
            left: track.left() - PAD,
            width: track.width() + 2. * PAD,
            start: Time::ZERO,
            span: duration,
        }
    }

    pub(crate) fn frame_width(&self, info: &CompInfo) -> f32 {
        (info.frame_duration().0 as f64 / self.per_point()) as f32
    }

    pub(crate) fn label_step(&self, info: &CompInfo) -> i64 {
        let w = self.frame_width(info);
        let spacing = theme::skin_style().timeline.label_spacing;
        if w >= spacing {
            1
        } else if w * 5. >= spacing {
            5
        } else {
            let second = widgets::timecode_base(info.frame_rate.as_f64());
            header::ruler_step(self.per_point(), info.frame_rate, spacing).max(second)
        }
    }

    pub(super) fn cell_colors(&self, info: &CompInfo) -> Option<[Color32; 4]> {
        (self.frame_width(info) >= 9.).then(|| cell_grays(theme::appearance()))
    }

    /// The column under the CTI continues below the layers, but the
    /// alternating backgrounds stop at the last row. Paint both before
    /// drawing any keys, markers or waveforms. The bar tint goes above bars.
    pub(super) fn cells(
        &self,
        p: &egui::Painter,
        info: &CompInfo,
        area: Rect,
        bottom: f32,
        now: Time,
        [ground, even, odd, highlight]: [Color32; 4],
    ) -> Rect {
        let width = self.frame_width(info);
        let rate = info.frame_rate;
        let x = |n| self.x(rate.frame_to_time(n).min(info.duration));
        let current = rate.time_to_frame(now);
        let column =
            Rect::from_x_y_ranges(x(current)..=x(current + 1), area.y_range()).intersect(area);
        let mut mesh = egui::Mesh::default();
        // Fade in over the last few points before switching to per-frame labels.
        let spacing = theme::skin_style().timeline.label_spacing;
        let fade = ((width - spacing + 6.) / 6.).clamp(0., 1.);
        if fade > 0. && bottom > area.top() {
            let colors = [even, odd].map(|c| theme::lerp(ground, c, fade));
            let first = rate.time_to_frame(self.t(area.left())).max(0);
            let last = rate.time_to_frame(self.t(area.right()).min(info.duration));
            let rows = area.with_max_y(bottom.min(area.bottom()));
            for n in first..=last {
                if n != current {
                    let r = Rect::from_x_y_ranges(x(n)..=x(n + 1), rows.y_range()).intersect(rows);
                    if r.is_positive() {
                        mesh.add_colored_rect(r, colors[(n % 2) as usize]);
                    }
                }
            }
        }
        if column.is_positive() {
            mesh.add_colored_rect(column, highlight);
        }
        if !mesh.is_empty() {
            p.add(Shape::mesh(mesh));
        }
        column
    }

    pub(crate) fn graph_rules(&self, p: &egui::Painter, info: &CompInfo, area: Rect) {
        let rate = info.frame_rate;
        let step = self.label_step(info);
        let first = rate.time_to_frame(self.start) / step * step;
        let end = rate.time_to_frame(self.start + self.span);
        let mut mesh = egui::Mesh::default();
        for f in (first..=end).step_by(step as usize) {
            let x = self.x(rate.frame_to_time(f));
            let r = Rect::from_x_y_ranges(x - 0.5..=x + 0.5, area.y_range());
            mesh.add_colored_rect(r, Color32::from_gray(24));
        }
        if !mesh.is_empty() {
            p.add(Shape::mesh(mesh));
        }
    }
}

#[test]
fn the_light_current_cell_stands_out_from_the_ground_and_both_neighbors() {
    let light = theme::Appearance::Light;
    let [ground, even, odd, highlight] = cell_grays(light).map(|c| theme::adjust(c, light).r());
    assert_eq!((ground, highlight), (234, 209));
    assert!(ground > even && even > odd && odd > highlight);
}
