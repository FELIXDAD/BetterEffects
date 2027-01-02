//! Selection controls in screen space, independent of the drawing zoom.

use super::{Canvas, Screen, Tool, ids, tr};
use bae_ui::{Icon, PanelContext, icons, suite};
use egui::{Align2, Color32 as C, FontId, Rect, Sense, Ui, pos2, vec2};

impl Canvas {
    pub(super) fn context_bar(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>, screen: Screen) {
        let input = suite::input::profile(1);
        let (frame, multi) = {
            let mut s = self.state.lock();
            if s.hide_context_bar
                || !matches!(
                    s.tool,
                    Tool::Selection | Tool::DirectSelection | Tool::GroupSelection
                )
                || !input.gesture("selection_bar", "select")
            {
                return;
            }
            let Some(frame) = s.frame(cx.stage) else {
                return;
            };
            (frame, s.selection(cx.stage).len() > 1)
        };
        let bounds = frame.to.transform_rect_bbox(frame.area);
        let selected = Rect::from_two_pos(
            screen.place_of(bounds.origin()),
            screen.place_of(bae_vector::kurbo::Point::new(bounds.x1, bounds.y1)),
        );
        let size = |name| input.measured(name).unwrap_or_default() as f32;
        let width = size(if multi {
            "context_multiple"
        } else {
            "context_single"
        });
        let height = size("context_height");
        let gap = size("context_gap");
        if !self.area.intersects(selected)
            || self.area.width() < width
            || self.area.height() < height
        {
            return;
        }
        let left =
            (selected.center().x - width / 2.).clamp(self.area.left(), self.area.right() - width);
        let mut top = selected.bottom() + gap;
        if top + height > self.area.bottom() {
            top = selected.top() - gap - height;
        }
        let origin = pos2(
            left,
            top.clamp(self.area.top(), self.area.bottom() - height),
        );
        let bar = Rect::from_min_size(origin, vec2(width, height));
        self.context_rect = Some(bar);
        self.context_paint.look(&self.state, cx.stage);
        let id = ui.id().with("selection.bar");
        let _ = ui.interact(bar, id, Sense::click_and_drag());
        let p = ui.painter().with_clip_rect(self.area);
        p.rect_filled(bar.expand(1.), 4., C::from_gray(45));
        p.rect_filled(bar, 3., C::from_gray(50));
        p.rect_filled(
            Rect::from_min_size(origin + vec2(6., 4.67), vec2(4., 26.67)),
            2.,
            C::from_gray(84),
        );
        let text = C::from_gray(215);
        let ink = C::from_gray(182);
        let control = |title: &str, x: f32, w: f32| {
            let r = Rect::from_center_size(origin + vec2(x, height / 2.), vec2(w, height - 8.));
            let hit = ui
                .interact(r, id.with(title), Sense::click())
                .on_hover_text(tr(title));
            if hit.hovered() || w > 32. {
                p.rect_filled(r, 3., C::from_gray(if hit.hovered() { 96 } else { 76 }));
            }
            if w > 32. {
                p.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    tr(title),
                    FontId::proportional(12.),
                    text,
                );
            }
            hit
        };
        if control("Generative Shape Fill", 86., 132.).clicked() {
            cx.notice(tr("Not done yet"));
        }
        let panel = |cx: &mut PanelContext<'_>, name: &str| {
            cx.invoke_with(
                bae_ui::action::ids::OPEN_PANEL,
                serde_json::json!({"id":name}),
            );
        };
        let icon = |label, x, symbol| {
            let hit = control(label, x, 27.);
            icons::paint(&p, hit.rect.shrink(5.), symbol, ink);
            hit.clicked()
        };
        if multi {
            if control("Generative Expand", 209., 106.).clicked() {
                cx.notice(tr("Not done yet"));
            }
            if icon("Group", 279., Icon::Selection) {
                cx.invoke("draw.group");
            }
            if icon("Align", 308.33, Icon::AlignCenter) {
                panel(cx, "ai.align");
            }
            if icon("Color", 339., Icon::ColorFill) {
                panel(cx, "ai.color");
            }
        } else {
            if control("Edit Path", 202.67, 93.33).clicked() {
                crate::tools::choose(cx, "direct_selection");
            }
            if icon("Lock", 325., Icon::Lock) {
                cx.invoke("draw.lock");
            }
        }
        let fill = control("Fill", if multi { 365. } else { 269. }, 25.);
        if let Some(paint) = &self.context_paint.items[0] {
            bae_ui_panels::colors::paint_tile(ui, fill.rect.shrink(5.), &paint.tile());
        } else {
            p.text(
                fill.rect.center(),
                Align2::CENTER_CENTER,
                "?",
                FontId::proportional(15.),
                text,
            );
        }
        if fill.clicked() {
            self.state.lock().stroke_in_front = false;
            panel(cx, "ai.color");
        }
        if icon("Stroke", if multi { 391. } else { 295. }, Icon::Menu) {
            panel(cx, "ai.stroke");
        }
        let more = control("More Options", width - 22., 29.);
        for dx in [-6., 0., 6.] {
            p.circle_filled(more.rect.center() + vec2(dx, 0.), 2., ink);
        }
        if input.gesture("selection_more", "click") {
            let w = size("context_menu_width");
            let h = size("context_menu_row");
            egui::Popup::menu(&more)
                .at_position(origin + vec2(width - 36., height - 4.))
                .gap(0.)
                .width(w)
                .frame(egui::Frame::NONE.fill(C::from_gray(50)).corner_radius(3.))
                .show(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    for label in [
                        "Show Properties Panel",
                        "Hide Bar",
                        "Reset Bar Position",
                        "Pin Bar Position",
                        "Quick Help",
                    ] {
                        let (r, hit) = ui.allocate_exact_size(vec2(w, h), Sense::click());
                        let p = ui.painter();
                        if hit.hovered() {
                            p.rect_filled(r, 0., C::from_gray(62));
                        }
                        p.text(
                            r.left_center() + vec2(41.33, 0.),
                            Align2::LEFT_CENTER,
                            tr(label),
                            FontId::proportional(12.),
                            text,
                        );
                        if hit.clicked() {
                            match label {
                                "Show Properties Panel" => panel(cx, crate::PROPERTIES),
                                "Hide Bar" => cx.invoke(ids::CONTEXT_BAR),
                                "Quick Help" => cx.notice(tr("Select a path to edit its points.")),
                                _ => cx.notice(tr("Not done yet")),
                            }
                            ui.close();
                        }
                    }
                });
        }
    }
}
