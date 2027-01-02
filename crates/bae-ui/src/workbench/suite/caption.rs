//! Main-window caption for the Windows preview. Only headings are painted
//! here. The shell opens the existing native submenu after the frame.
use super::{Workbench, leonardo};
use crate::{MenuTree, a11y::Accessible as _, menu, theme::color, tr};
use egui::{
    Align2, Color32, Context, CursorIcon, FontId, Id, Key, Modifiers, PointerButton, Pos2, Rect,
    Sense, Stroke, StrokeKind, Ui, ViewportCommand, pos2, vec2, viewport::ResizeDirection,
};
use std::sync::Arc;

#[derive(Clone)]
struct Heading {
    text: String,
    key: Option<Key>,
}

fn id() -> Id {
    Id::new("suite.caption")
}

pub fn install(ctx: &Context, tree: &MenuTree) {
    let labels: Vec<_> = tree
        .menus
        .iter()
        .filter(|(name, _)| name != menu::APP_MENU)
        .map(|(name, _)| Heading {
            text: tree.name(name).to_owned(),
            key: menu::mnemonic(name).and_then(|c| Key::from_name(&c.to_string())),
        })
        .collect();
    ctx.data_mut(|d| d.insert_temp(id(), Arc::new(labels)));
}

/// Space reserved above custom workspace toolbars in this window.
pub fn height(ctx: &Context) -> f32 {
    if ctx.data(|d| d.get_temp::<Arc<Vec<Heading>>>(id()).is_some()) {
        HEIGHT
    } else {
        0.
    }
}

pub fn take_menu(ctx: &Context) -> Option<(usize, Pos2)> {
    ctx.data_mut(|d| d.remove_temp(id().with("popup")))
}

const HEIGHT: f32 = 32.;
const BUTTON: f32 = 46.;

impl Workbench {
    pub(in crate::workbench) fn caption(
        &mut self,
        ui: &mut Ui,
        title: &str,
        modal: bool,
    ) -> Option<Rect> {
        let labels = ui.data(|d| d.get_temp::<Arc<Vec<Heading>>>(id()))?;
        let whole = ui.max_rect();
        let row = Rect::from_min_size(whole.min, vec2(whole.width(), HEIGHT));
        let controls = row.right() - 3. * BUTTON;
        let bar = Rect::from_min_max(row.min, pos2(controls, row.bottom()));
        let index = self.suite_index();
        let (bg, fg, active) = if index == 4 {
            (leonardo::BAR, leonardo::TEXT, leonardo::TOP)
        } else if self.active == "blender" {
            (
                Color32::from_gray(37),
                Color32::from_gray(224),
                Color32::from_gray(73),
            )
        } else {
            (color::TITLE_BAR, color::TEXT_STRONG, color::HOVER)
        };
        ui.painter().rect_filled(row, 0., bg);
        let maxed = ui.input(|i| i.viewport().maximized.unwrap_or(false));
        buttons(ui, row, maxed, fg, active);

        // Reserve the entire switch target, including the two scene-layout
        // controls. Text widths are measured in the active font, in points.
        let end = controls - if index == 5 { 108. } else { 44. };
        let room = (end - 168.).max(row.left() + 40.);
        let mut x = row.left() + 6.;
        let mut open = None;
        let mut overflow = None;
        let keys = !modal
            && !self.chooser_open()
            && !ui.ctx().text_edit_focused()
            && !egui::Popup::is_any_open(ui.ctx());
        let profile = super::input::profile(index);
        for (i, label) in labels.iter().enumerate() {
            let activate = keys
                && label.key.is_some_and(|key| {
                    !profile.uses_alt(&self.active, key)
                        && ui.input_mut(|input| input.consume_key(Modifiers::ALT, key))
                });
            let g = ui
                .painter()
                .layout_no_wrap(label.text.clone(), FontId::proportional(12.), fg);
            let width = g.size().x + 16.;
            if overflow.is_some() || x + width > room - 30. {
                overflow.get_or_insert(i);
                if activate {
                    open = Some((i, pos2(x, row.bottom())));
                }
                continue;
            }
            let cell = Rect::from_min_size(pos2(x, row.top() + 3.), vec2(width, HEIGHT - 6.));
            let hit = ui
                .interact(cell, id().with(i), Sense::click())
                .labeled(egui::WidgetType::Button, &label.text);
            if hit.hovered() || hit.is_pointer_button_down_on() {
                ui.painter().rect_filled(cell, 3., active);
            }
            let at = cell.center() - g.size() * 0.5;
            ui.painter().galley(at, g, fg);
            if !modal && (activate || hit.clicked()) {
                open = Some((i, pos2(x, row.bottom())));
            }
            x += width;
        }
        if let Some(first) = overflow {
            let cell = Rect::from_min_size(pos2(x, row.top() + 3.), vec2(30., HEIGHT - 6.));
            let hit = ui.interact(cell, id().with("more"), Sense::click());
            if hit.hovered() {
                ui.painter().rect_filled(cell, 3., active);
            }
            ui.painter().text(
                cell.center(),
                Align2::CENTER_CENTER,
                "»",
                FontId::proportional(16.),
                fg,
            );
            if !modal {
                egui::Popup::menu(&hit).show(|ui| {
                    for (i, label) in labels.iter().enumerate().skip(first) {
                        if ui.button(&label.text).clicked() {
                            open = Some((i, pos2(x, row.bottom())));
                            ui.close();
                        }
                    }
                });
            }
            x += cell.width();
        }
        if let Some(request) = open {
            ui.data_mut(|d| d.insert_temp(id().with("popup"), request));
        }

        let drag = Rect::from_min_max(pos2(x, row.top()), pos2(end, row.bottom()));
        let hit = ui.interact(drag, id().with("move"), Sense::click_and_drag());
        let clip = drag.shrink2(vec2(8., 0.));
        if clip.is_positive() {
            let g = ui
                .painter()
                .layout_no_wrap(title.to_owned(), FontId::proportional(12.), fg);
            let left = (row.center().x - g.size().x * 0.5)
                .clamp(clip.left(), (clip.right() - g.size().x).max(clip.left()));
            let at = pos2(left, row.center().y - g.size().y * 0.5);
            ui.painter_at(clip).galley(at, g, fg);
        }
        if crate::clicks::double_clicked(&hit) {
            ui.ctx()
                .send_viewport_cmd(ViewportCommand::Maximized(!maxed));
        } else if hit.drag_started_by(PointerButton::Primary) {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if index == 5 {
            self.layout_controls(ui, bar);
        }
        Some(bar)
    }
}

fn buttons(ui: &Ui, row: Rect, maxed: bool, ink: Color32, hover: Color32) {
    let zoom = if maxed { "Restore" } else { "Maximize" };
    for (i, (name, action)) in [
        ("Minimize", ViewportCommand::Minimized(true)),
        (zoom, ViewportCommand::Maximized(!maxed)),
        ("Close", ViewportCommand::Close),
    ]
    .into_iter()
    .enumerate()
    {
        let x = row.right() - (3 - i) as f32 * BUTTON;
        let cell = Rect::from_min_size(pos2(x, row.top()), vec2(BUTTON, HEIGHT));
        let hit = ui
            .interact(cell, id().with(("window", i)), Sense::click())
            .labeled(egui::WidgetType::Button, tr(name))
            .on_hover_text(tr(name));
        let close = hit.hovered() && i == 2;
        if hit.hovered() {
            ui.painter().rect_filled(
                cell,
                0.,
                if close {
                    Color32::from_rgb(196, 43, 28)
                } else {
                    hover
                },
            );
        }
        let pen = Stroke::new(1., if close { Color32::WHITE } else { ink });
        let p = ui.painter();
        let c = cell.center();
        let rect = Rect::from_center_size(c, vec2(10., 10.));
        match i {
            0 => {
                p.hline(rect.x_range(), c.y, pen);
            }
            1 if maxed => {
                let r = rect.shrink(1.);
                let back = r.translate(vec2(1., -1.));
                let front = r.translate(vec2(-1., 1.));
                p.rect_stroke(front, 0., pen, StrokeKind::Inside);
                p.hline(back.x_range(), back.top(), pen);
                p.vline(back.right(), back.y_range(), pen);
                p.vline(back.left(), back.top()..=front.top(), pen);
                p.hline(front.right()..=back.right(), back.bottom(), pen);
            }
            1 => {
                p.rect_stroke(rect, 0., pen, StrokeKind::Inside);
            }
            _ => {
                p.line_segment([rect.left_top(), rect.right_bottom()], pen);
                p.line_segment([rect.left_bottom(), rect.right_top()], pen);
            }
        }
        if hit.clicked() {
            ui.ctx().send_viewport_cmd(action);
        }
    }
}

/// Keep resizing in the OS move loop, including per-monitor DPI changes.
pub(in crate::workbench) fn edges(ui: &Ui) {
    use ResizeDirection as D;
    let skip = ui.input(|i| {
        let v = i.viewport();
        v.maximized.unwrap_or(false) || v.fullscreen.unwrap_or(false)
    });
    if skip {
        return;
    }
    let r = ui.max_rect();
    let w = 4.;
    let c = 7.;
    let (l, t, b, e) = (r.left(), r.top(), r.bottom(), r.right());
    for (i, (d, cursor, [x, y, x1, y1])) in [
        (
            D::West,
            CursorIcon::ResizeHorizontal,
            [l, t + c, l + w, b - c],
        ),
        (
            D::East,
            CursorIcon::ResizeHorizontal,
            [e - w, t + c, e, b - c],
        ),
        (
            D::North,
            CursorIcon::ResizeVertical,
            [l + c, t, e - c, t + w],
        ),
        (
            D::South,
            CursorIcon::ResizeVertical,
            [l + c, b - w, e - c, b],
        ),
        (D::NorthWest, CursorIcon::ResizeNwSe, [l, t, l + c, t + c]),
        (D::SouthEast, CursorIcon::ResizeNwSe, [e - c, b - c, e, b]),
        (D::NorthEast, CursorIcon::ResizeNeSw, [e - c, t, e, t + c]),
        (D::SouthWest, CursorIcon::ResizeNeSw, [l, b - c, l + c, b]),
    ]
    .into_iter()
    .enumerate()
    {
        let hit = ui
            .interact(
                Rect::from_min_max(pos2(x, y), pos2(x1, y1)),
                id().with(("resize", i)),
                Sense::drag(),
            )
            .on_hover_cursor(cursor);
        if hit.drag_started_by(PointerButton::Primary) {
            ui.ctx().send_viewport_cmd(ViewportCommand::BeginResize(d));
        }
    }
}
