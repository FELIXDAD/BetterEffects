//! Flat Blender-style controls. Icons are simple geometry, not traced artwork.

use super::theme;
use bae_ui::PanelContext;
use bae_ui::action::ids;
use egui::{Align2, Color32, FontId, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2, pos2, vec2};
use serde_json::json;

pub fn notice(cx: &mut PanelContext<'_>, text: &str) {
    cx.invoke_with(ids::NOTICE, json!({"text": super::text(text)}));
}

/// A menu title with no gray button fill, matching the flat top bar.
pub fn flat_menu(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) -> Response {
    // A normal button grows to the free width of the row and shoves the rest off.
    let resp = header_button(ui, label);
    egui::Popup::menu(&resp).show(add);
    resp
}

pub fn unfinished(cx: &mut PanelContext<'_>) {
    notice(cx, "Not implemented yet.");
}

/// A menu-bar label with no button chrome.
pub fn bar_label(ui: &mut Ui, text: &str, on: bool) -> Response {
    let color = if on { theme::TEXT } else { theme::TEXT_DIM };
    let font = FontId::proportional(theme::FONT);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, color);
    let (rect, resp) = ui.allocate_exact_size(
        vec2(
            galley.size().x + 14.0,
            ui.available_height().clamp(18.0, 32.0),
        ),
        Sense::click(),
    );
    if on || resp.hovered() {
        ui.painter().rect_filled(
            rect.shrink2(vec2(1.0, 5.0)),
            6.0,
            if on {
                theme::TAB_ON
            } else {
                Color32::from_white_alpha(16)
            },
        );
    }
    ui.painter()
        .galley(rect.center() - galley.size() * 0.5, galley, color);
    resp
}

pub fn header_button(ui: &mut Ui, text: &str) -> Response {
    let font = FontId::proportional(theme::FONT);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, theme::TEXT);
    let (rect, resp) =
        ui.allocate_exact_size(vec2(galley.size().x + 12.0, theme::HEADER), Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, 4.0, Color32::from_white_alpha(18));
    }
    ui.painter()
        .galley(rect.center() - galley.size() * 0.5, galley, theme::TEXT);
    resp
}

pub fn fill(ui: &Ui, rect: Rect, color: Color32) {
    ui.painter().rect_filled(rect, 0.0, color);
}

pub fn text_at(ui: &Ui, pos: Pos2, align: Align2, text: &str, color: Color32) {
    ui.painter()
        .text(pos, align, text, FontId::proportional(theme::FONT), color);
}

pub fn triangle(ui: &Ui, center: Pos2, open: bool, color: Color32) {
    let p = ui.painter();
    let pts = if open {
        vec![
            center + vec2(-4.0, -2.0),
            center + vec2(4.0, -2.0),
            center + vec2(0.0, 3.0),
        ]
    } else {
        vec![
            center + vec2(-2.5, -4.0),
            center + vec2(-2.5, 4.0),
            center + vec2(3.5, 0.0),
        ]
    };
    p.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
}

pub fn check_box(ui: &Ui, rect: Rect, on: bool) {
    let c = if on { theme::TEXT } else { theme::TEXT_DIM };
    let p = ui.painter();
    let box_rect = Rect::from_center_size(rect.center(), vec2(9.0, 9.0));
    p.rect_stroke(
        box_rect,
        1.0,
        Stroke::new(1.0, c),
        egui::StrokeKind::Inside,
    );
    if on {
        let m = rect.center();
        p.line_segment(
            [m + vec2(-2.5, 0.0), m + vec2(-0.6, 2.2)],
            Stroke::new(1.2, c),
        );
        p.line_segment(
            [m + vec2(-0.6, 2.2), m + vec2(3.0, -2.4)],
            Stroke::new(1.2, c),
        );
    }
}

/// Uncolored collection box. A fill is drawn only when scene data supplies one.
pub fn collection_mark(ui: &Ui, rect: Rect, color: Option<Color32>) {
    let p = ui.painter();
    let chip = Rect::from_center_size(rect.center(), vec2(11.0, 9.0));
    if let Some(color) = color {
        p.rect_filled(chip, 1.5, color);
    }
    p.rect_stroke(
        chip,
        1.5,
        Stroke::new(1.0, theme::TEXT_DIM),
        egui::StrokeKind::Inside,
    );
}

pub fn eye(ui: &Ui, rect: Rect, on: bool) {
    let c = if on { theme::TEXT } else { theme::TEXT_DIM };
    let p = ui.painter();
    let mid = rect.center();
    p.circle_stroke(mid, 4.5, Stroke::new(1.1, c));
    p.circle_filled(mid, if on { 1.6 } else { 0.8 }, c);
}

pub fn camera_icon(ui: &Ui, rect: Rect, on: bool) {
    let c = if on { theme::TEXT } else { theme::TEXT_DIM };
    let p = ui.painter();
    let mid = rect.center();
    p.line_segment(
        [mid + vec2(-5.0, 2.0), mid + vec2(5.0, 2.0)],
        Stroke::new(1.1, c),
    );
    p.line_segment(
        [mid + vec2(-4.0, 2.0), mid + vec2(-2.0, -3.0)],
        Stroke::new(1.1, c),
    );
    p.line_segment(
        [mid + vec2(4.0, 2.0), mid + vec2(2.0, -3.0)],
        Stroke::new(1.1, c),
    );
    p.line_segment(
        [mid + vec2(-2.0, -3.0), mid + vec2(2.0, -3.0)],
        Stroke::new(1.1, c),
    );
}

pub fn kind_icon(ui: &Ui, rect: Rect, kind: &str) {
    let p = ui.painter();
    let c = theme::TEXT_DIM;
    let mid = rect.center();
    match kind {
        "mesh" => {
            let r = Rect::from_center_size(mid, Vec2::splat(9.0));
            p.rect_stroke(r, 1.0, Stroke::new(1.1, c), egui::StrokeKind::Inside);
        }
        "camera" => camera_icon(ui, rect, true),
        "light" => {
            p.circle_stroke(mid, 3.5, Stroke::new(1.1, theme::ORANGE));
            p.circle_filled(mid, 1.2, theme::ORANGE);
        }
        _ => {
            p.circle_filled(mid, 2.0, c);
        }
    }
}

/// Gray number cell: axis letter, value, left and right steppers.
/// `Some(true)` while dragging, `Some(false)` when the edit should commit.
pub fn num_cell(
    ui: &mut Ui,
    value: &mut f64,
    letter: &str,
    color: Color32,
    width: f32,
    speed: f64,
    decimals: usize,
    unit: &str,
) -> Option<bool> {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, theme::NUM_H), Sense::click_and_drag());
    let p = ui.painter();
    p.rect_filled(rect, f32::from(theme::RADIUS), theme::NUM);
    p.rect_stroke(
        rect,
        f32::from(theme::RADIUS),
        Stroke::new(1.0, theme::NUM_EDGE),
        egui::StrokeKind::Inside,
    );
    let arrow = 8.0;
    let left = Rect::from_min_size(rect.min, vec2(arrow, rect.height()));
    let right = Rect::from_min_size(
        pos2(rect.right() - arrow, rect.top()),
        vec2(arrow, rect.height()),
    );
    let arrow_ink = Color32::from_rgb(186, 186, 186);
    chevron(p, left.center(), true, arrow_ink);
    chevron(p, right.center(), false, arrow_ink);
    let font = FontId::proportional(theme::FONT);
    let letter_w = if letter.is_empty() { 0.0 } else { 11.0 };
    if !letter.is_empty() {
        p.text(
            pos2(rect.left() + arrow + 1.0, rect.center().y),
            Align2::LEFT_CENTER,
            letter,
            font.clone(),
            color,
        );
    }
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        fit_decimals(
            *value,
            decimals,
            unit,
            rect.width() - arrow * 2.0 - letter_w - 6.0,
        ),
        font,
        theme::TEXT,
    );
    if resp.dragged() {
        *value += f64::from(resp.drag_delta().x) * speed;
        return Some(true);
    }
    if resp.drag_stopped() {
        return Some(false);
    }
    if resp.clicked()
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let step = if ui.input(|i| i.modifiers.shift) {
            speed * 10.0
        } else {
            speed.max(0.1)
        };
        if left.contains(pos) {
            *value -= step;
            return Some(false);
        }
        if right.contains(pos) {
            *value += step;
            return Some(false);
        }
    }
    None
}

/// Drop decimals until the text fits the cell. The stored value is unchanged.
fn fit_decimals(value: f64, decimals: usize, unit: &str, room: f32) -> String {
    if unit == " m" && value.abs() < 5e-4 {
        return "0 m".to_owned();
    }
    if unit == "°" && value.abs() < 0.05 {
        return "0°".to_owned();
    }
    let mut d = decimals;
    loop {
        let shown = format!("{value:.d$}{unit}");
        if d == 0 || shown.len() as f32 * 6.2 <= room.max(24.0) {
            return shown;
        }
        d -= 1;
    }
}

/// Rounded menu with a label and a downward arrow.
pub fn dropdown(ui: &mut Ui, label: &str) -> Response {
    let font = FontId::proportional(theme::FONT);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, theme::TEXT);
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 22.0, 20.0), Sense::click());
    let bg = if resp.hovered() {
        Color32::from_rgb(70, 70, 70)
    } else {
        Color32::from_rgb(54, 54, 54)
    };
    ui.painter().rect_filled(rect, 4.0, bg);
    ui.painter().galley(
        pos2(rect.left() + 7.0, rect.center().y - galley.size().y * 0.5),
        galley,
        theme::TEXT,
    );
    chevron(
        ui.painter(),
        pos2(rect.right() - 8.0, rect.center().y),
        false,
        theme::TEXT_DIM,
    );
    resp
}

/// Small editor-type mark at the left of an area header. Clicking it is unfinished.
pub fn editor_mark(ui: &Ui, salt: &str, rect: Rect) -> Response {
    let resp = ui.interact(rect, ui.id().with(("blend.editor", salt)), Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, 3.0, Color32::from_white_alpha(18));
    }
    let p = ui.painter();
    let c = rect.center();
    let box_r = Rect::from_center_size(c, vec2(11.0, 9.0));
    p.rect_stroke(
        box_r,
        1.0,
        Stroke::new(1.1, theme::TEXT),
        egui::StrokeKind::Inside,
    );
    p.line_segment(
        [c + vec2(-5.5, -1.2), c + vec2(5.5, -1.2)],
        Stroke::new(1.1, theme::TEXT),
    );
    resp
}

fn chevron(p: &egui::Painter, center: Pos2, left: bool, color: Color32) {
    // The joint sits at x = -d, so a left arrow uses a positive d.
    let d = if left { 1.0 } else { -1.0 };
    p.line_segment(
        [center + vec2(d * 2.0, -3.0), center + vec2(-d * 1.0, 0.0)],
        Stroke::new(1.0, color),
    );
    p.line_segment(
        [center + vec2(-d * 1.0, 0.0), center + vec2(d * 2.0, 3.0)],
        Stroke::new(1.0, color),
    );
}
