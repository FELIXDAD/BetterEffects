//! Playback bar and the bottom status line. Drawn over the timeline cell.

use super::{text, theme, widgets};
use crate::common;
use bae_model::Time;
use bae_motion::query;
use bae_ui::PanelContext;
use egui::{Align2, Color32, Context, FontId, Id, Rect, Sense, Stroke, Ui, pos2, vec2};

pub fn show(ctx: &Context, cx: &mut PanelContext<'_>) {
    let screen = ctx.content_rect();
    if screen.height() < 80.0 {
        return;
    }
    let status = Rect::from_min_max(
        pos2(screen.left(), screen.bottom() - theme::STATUS),
        screen.max,
    );
    status_bar(ctx, status);
    let regions = ctx.data(|d| {
        d.get_temp::<Vec<(String, Rect)>>(Id::new("blend.regions"))
            .unwrap_or_default()
    });
    let Some(comp_rect) = regions
        .iter()
        .find(|(name, _)| name == "composition")
        .map(|(_, rect)| *rect)
    else {
        return;
    };
    let bar = Rect::from_min_max(
        pos2(comp_rect.left(), comp_rect.bottom() + 2.0),
        pos2(comp_rect.right(), status.top() - 1.0),
    );
    if bar.height() < 28.0 || bar.width() < 120.0 {
        return;
    }
    egui::Area::new(Id::new("blend.timeline"))
        .order(egui::Order::Foreground)
        .fixed_pos(bar.min)
        .show(ctx, |ui| {
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(bar));
            transport(&mut child, cx, bar);
        });
}

fn status_bar(ctx: &Context, rect: Rect) {
    egui::Area::new(Id::new("blend.status"))
        .order(egui::Order::Foreground)
        .fixed_pos(rect.min)
        .interactable(false)
        .show(ctx, |ui| {
            let p = ui.painter();
            p.rect_filled(rect, 0.0, theme::TOP);
            let hint = format!(
                "{}    {}    {}    {}",
                text("Left mouse: select"),
                text("Middle mouse: orbit"),
                text("Shift middle mouse: pan"),
                text("Wheel: zoom"),
            );
            p.text(
                rect.left_center() + vec2(8.0, 0.0),
                Align2::LEFT_CENTER,
                hint,
                FontId::proportional(11.0),
                theme::TEXT_DIM,
            );
            p.text(
                rect.right_center() + vec2(-10.0, 0.0),
                Align2::RIGHT_CENTER,
                "rimfx",
                FontId::proportional(11.0),
                theme::TEXT_DIM,
            );
        });
}

fn transport(ui: &mut Ui, cx: &mut PanelContext<'_>, rect: Rect) {
    widgets::fill(ui, rect, theme::HEADER_BG);
    let session = common::session(cx.resources);
    let comp = session.lock().active_comp.clone();
    let Some(comp) = comp else {
        return;
    };
    let Some(info) = query::comp_info(cx.stage, &comp) else {
        return;
    };
    let playing = session.lock().is_playing();
    let now = session.lock().time(&comp);
    let rate = info.frame_rate;
    let mut frame = rate.time_to_frame(now) as f64;
    let mut start = rate.time_to_frame(info.work_area.start) as f64;
    let mut end = rate.time_to_frame(info.work_area.end) as f64;
    let header_h = theme::HEADER.min(rect.height() - 14.0).max(22.0);
    let header = Rect::from_min_size(rect.min, vec2(rect.width(), header_h));
    let ruler = Rect::from_min_max(pos2(rect.left(), header.bottom()), rect.max);
    draw_ruler(ui, ruler, &info, now);
    if let Some(time) = scrub(ui, ruler, &info) {
        let session = common::session(cx.resources);
        session.lock().scrub_to(cx, &info, time, false);
    }
    let mark = Rect::from_min_size(
        header.min + vec2(4.0, (header_h - 18.0) * 0.5),
        vec2(20.0, 18.0),
    );
    if widgets::editor_mark(ui, "timeline", mark).clicked() {
        widgets::unfinished(cx);
    }
    let fields_w = 3.0 * 64.0 + 8.0;
    let fields = Rect::from_min_max(
        pos2(header.right() - fields_w - 4.0, header.top()),
        pos2(header.right() - 4.0, header.bottom()),
    );
    let buttons_w = 5.0 * 26.0;
    let mut bx = header.center().x - buttons_w * 0.5;
    if bx + buttons_w > fields.left() - 6.0 {
        bx = fields.left() - 6.0 - buttons_w;
    }
    let buttons = Rect::from_min_size(
        pos2(bx.max(mark.right() + 4.0), header.top()),
        vec2(buttons_w, header.height()),
    );
    let mut row = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(buttons)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    if icon_button(&mut row, "jump_start").clicked() {
        let session = common::session(cx.resources);
        session
            .lock()
            .scrub_to(cx, &info, info.work_area.start, false);
    }
    if icon_button(&mut row, "prev").clicked() {
        let session = common::session(cx.resources);
        let t = (now - info.frame_duration()).max(Time::ZERO);
        session.lock().scrub_to(cx, &info, t, false);
    }
    if icon_button(&mut row, if playing { "pause" } else { "play" }).clicked() {
        let session = common::session(cx.resources);
        let mut s = session.lock();
        if s.is_playing() {
            s.stop();
        } else {
            s.play(&info);
        }
    }
    if icon_button(&mut row, "next").clicked() {
        let session = common::session(cx.resources);
        let t = now + info.frame_duration();
        session.lock().scrub_to(cx, &info, t, false);
    }
    if icon_button(&mut row, "jump_end").clicked() {
        let session = common::session(cx.resources);
        let t = (info.work_area.end - info.frame_duration()).max(Time::ZERO);
        session.lock().scrub_to(cx, &info, t, false);
    }
    let mut fields_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(fields)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    fields_ui.spacing_mut().item_spacing.x = 4.0;
    let commit_frame = widgets::num_cell(
        &mut fields_ui,
        &mut frame,
        "",
        theme::TEXT,
        64.0,
        1.0,
        0,
        "",
    );
    let commit_start = widgets::num_cell(
        &mut fields_ui,
        &mut start,
        "",
        theme::TEXT_DIM,
        64.0,
        1.0,
        0,
        "",
    );
    let commit_end = widgets::num_cell(
        &mut fields_ui,
        &mut end,
        "",
        theme::TEXT_DIM,
        64.0,
        1.0,
        0,
        "",
    );
    if commit_frame.is_some() {
        let session = common::session(cx.resources);
        session
            .lock()
            .scrub_to(cx, &info, rate.frame_to_time(frame.round() as i64), false);
    }
    if commit_start == Some(false) || commit_end == Some(false) {
        cx.invoke_with(
            "comp.set_work_area",
            serde_json::json!({
                "comp": comp,
                "start": rate.frame_to_time(start.round() as i64),
                "end": rate.frame_to_time(end.round() as i64),
            }),
        );
    }
}

fn draw_ruler(ui: &Ui, rect: Rect, info: &query::CompInfo, now: Time) {
    let p = ui.painter();
    p.rect_filled(rect, 0.0, theme::TOP);
    let frames = info.frame_count().max(1) as f32;
    let step = if frames > rect.width() { 10.0 } else { 1.0 };
    let mut f = 0.0;
    while f <= frames {
        let x = rect.left() + (f / frames) * rect.width();
        let major = (f as i32) % 10 == 0;
        p.line_segment(
            [
                pos2(x, rect.bottom()),
                pos2(x, rect.bottom() - if major { 8.0 } else { 4.0 }),
            ],
            Stroke::new(1.0, theme::TEXT_DIM),
        );
        f += step;
    }
    let at = info.frame_rate.time_to_frame(now).max(0) as f32;
    let x = rect.left() + (at / frames) * rect.width();
    p.line_segment(
        [pos2(x, rect.top()), pos2(x, rect.bottom())],
        Stroke::new(1.5, theme::PLAYHEAD),
    );
    p.text(
        pos2(x + 4.0, rect.center().y),
        Align2::LEFT_CENTER,
        format!("{at:.0}"),
        FontId::proportional(10.0),
        theme::PLAYHEAD,
    );
}

fn scrub(ui: &Ui, rect: Rect, info: &query::CompInfo) -> Option<Time> {
    let resp = ui.interact(rect, Id::new("blend.scrub"), Sense::click_and_drag());
    if !(resp.dragged() || resp.clicked()) {
        return None;
    }
    let x = resp
        .interact_pointer_pos()?
        .x
        .clamp(rect.left(), rect.right());
    let frames = info.frame_count().max(1) as f32;
    let frame = ((x - rect.left()) / rect.width() * frames).round() as i64;
    Some(info.frame_rate.frame_to_time(frame))
}

fn icon_button(ui: &mut Ui, kind: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(26.0, 22.0), Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, 4.0, Color32::from_white_alpha(18));
    }
    let c = rect.center();
    let p = ui.painter();
    let color = theme::TEXT;
    match kind {
        "play" => point(p, c, 1.0, color),
        "pause" => {
            p.line_segment(
                [c + vec2(-3.0, -5.0), c + vec2(-3.0, 5.0)],
                Stroke::new(1.6, color),
            );
            p.line_segment(
                [c + vec2(3.0, -5.0), c + vec2(3.0, 5.0)],
                Stroke::new(1.6, color),
            );
        }
        "prev" => point(p, c, -1.0, color),
        "next" => point(p, c, 1.0, color),
        "jump_end" => {
            point(p, c + vec2(-2.0, 0.0), 1.0, color);
            p.line_segment(
                [c + vec2(6.0, -5.0), c + vec2(6.0, 5.0)],
                Stroke::new(1.5, color),
            );
        }
        _ => {
            p.line_segment(
                [c + vec2(-6.0, -5.0), c + vec2(-6.0, 5.0)],
                Stroke::new(1.5, color),
            );
            point(p, c + vec2(2.0, 0.0), -1.0, color);
        }
    }
    resp
}

fn point(p: &egui::Painter, c: egui::Pos2, dir: f32, color: Color32) {
    p.add(egui::Shape::convex_polygon(
        vec![
            c + vec2(-3.5 * dir, -4.5),
            c + vec2(-3.5 * dir, 4.5),
            c + vec2(5.0 * dir, 0.0),
        ],
        color,
        Stroke::NONE,
    ));
}
