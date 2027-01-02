//! Color and workspace controls for the photo workspace. Foreground and
//! background are shared with the brush and toolbox, outside the document.
use crate::{state, tools};
use bae_ui::{
    Panel, PanelContext, TabInfo,
    icons::{self, Icon},
    tr,
};
use egui::{Color32 as C, Rect, Sense, Stroke, Ui, pos2, vec2};

#[derive(Default)]
pub(super) struct Color {
    hue: f32,
    background: bool,
}

fn rgb(hue: f32, saturation: f32, value: f32) -> [f64; 3] {
    [5., 3., 1.].map(|n| {
        let k = (n + hue * 6.) % 6.;
        f64::from(value * (1. - saturation * k.min(4. - k).clamp(0., 1.)))
    })
}

fn tint(hue: f32) -> C {
    let [r, g, b] = rgb(hue, 1., 1.).map(|v| (v * 255.).round() as u8);
    C::from_rgb(r, g, b)
}

fn ramp(ui: &Ui, r: Rect, colors: [C; 4]) {
    let mut m = egui::Mesh::default();
    for (p, c) in [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
    ]
    .into_iter()
    .zip(colors)
    {
        m.colored_vertex(p, c);
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(2, 3, 0);
    ui.painter().add(m);
}

impl Panel for Color {
    fn tab(&self, _: &PanelContext<'_>) -> TabInfo {
        TabInfo::new(tr("Color"))
    }

    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>) {
        let state = state::of(cx.resources);
        let (fg, bg) = {
            let s = state.lock();
            (s.foreground, s.background)
        };
        let body = ui.max_rect().shrink2(vec2(8., 10.));
        if body.width() < 83. || body.height() < 24. {
            return;
        }
        let icons = Rect::from_min_size(body.min, vec2(30., 32.));
        let [front, back] = tools::colors(ui, icons, fg, bg);
        for (r, background, name) in [
            (back, true, "Set background color"),
            (front, false, "Set foreground color"),
        ] {
            let hit = ui
                .interact(r, ui.id().with(background), Sense::click())
                .on_hover_text(tr(name));
            if hit.clicked() {
                self.background = background;
            }
        }
        let selected = if self.background { back } else { front };
        ui.painter().rect_stroke(
            selected.expand(1.),
            0.,
            Stroke::new(1., C::WHITE),
            egui::StrokeKind::Outside,
        );
        let [r, g, b] = (if self.background { bg } else { fg }).map(|v| v.clamp(0., 1.) as f32);
        let value = r.max(g).max(b);
        let delta = value - r.min(g).min(b);
        let saturation = if value > 0. { delta / value } else { 0. };
        if delta > 0. {
            let h = if value == r {
                (g - b) / delta
            } else if value == g {
                2. + (b - r) / delta
            } else {
                4. + (r - g) / delta
            };
            self.hue = h.rem_euclid(6.) / 6.;
        }
        let field = body
            .with_min_x(body.left() + 36.)
            .with_max_x(body.right() - 35.);
        let hue = body.with_min_x(body.right() - 21.);
        let step = hue.height() / 6.;
        for i in 0..6 {
            let band =
                Rect::from_min_size(hue.min + vec2(0., i as f32 * step), vec2(hue.width(), step));
            let (top, bottom) = (tint(1. - i as f32 / 6.), tint(1. - (i + 1) as f32 / 6.));
            ramp(ui, band, [top, top, bottom, bottom]);
        }
        let mut next = None;
        let change = ui.interact(hue, ui.id().with("hue"), Sense::click_and_drag());
        if let Some(pt) = change.interact_pointer_pos() {
            self.hue = 1. - ((pt.y - hue.top()) / hue.height()).clamp(0., 1.);
            next = Some(rgb(self.hue, saturation, value));
        }
        let y = hue.bottom() - hue.height() * self.hue;
        ui.painter()
            .hline(hue.expand(2.).x_range(), y, Stroke::new(3., C::BLACK));
        ui.painter()
            .hline(hue.expand(2.).x_range(), y, Stroke::new(1., C::WHITE));
        let pure = tint(self.hue);
        ramp(ui, field, [C::WHITE, pure, pure, C::WHITE]);
        ramp(
            ui,
            field,
            [C::TRANSPARENT, C::TRANSPARENT, C::BLACK, C::BLACK],
        );
        let pick = ui.interact(field, ui.id().with("sv"), Sense::click_and_drag());
        if let Some(pt) = pick.interact_pointer_pos() {
            let uv = (pt - field.min) / field.size();
            next = Some(rgb(self.hue, uv.x.clamp(0., 1.), 1. - uv.y.clamp(0., 1.)));
        }
        let pt = pos2(
            field.left() + field.width() * saturation,
            field.bottom() - field.height() * value,
        );
        for (radius, c) in [(4., C::BLACK), (3., C::WHITE)] {
            ui.painter().circle_stroke(pt, radius, Stroke::new(1., c));
        }
        if let Some(c) = next {
            let mut s = state.lock();
            if self.background {
                s.background = c;
            } else {
                s.foreground = c;
            }
            ui.ctx().request_repaint();
        }
    }
}

pub(super) struct Rail;
impl Panel for Rail {
    fn tab(&self, _: &PanelContext<'_>) -> TabInfo {
        TabInfo::new(tr("History"))
    }
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>) {
        let at = ui.max_rect().center_top() + vec2(0., 16.);
        for (i, (icon, label, id)) in [
            (Icon::PaneRenderTime, "History", "ps.history"),
            (Icon::Play, "Actions", "ps.actions"),
        ]
        .into_iter()
        .enumerate()
        {
            let r = Rect::from_center_size(at + vec2(0., i as f32 * 30.), vec2(30., 27.));
            let hit = ui
                .interact(r, ui.id().with(id), Sense::click())
                .on_hover_text(tr(label));
            if hit.hovered() {
                ui.painter().rect_filled(r, 2., C::from_gray(97));
            }
            icons::paint(ui.painter(), r.shrink(5.), icon, C::from_gray(220));
            if hit.clicked() {
                cx.open_panel(id);
            }
        }
    }
}
