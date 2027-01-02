//! Times as editors write them, and the field one is typed or dragged in.

use crate::habits::profile;
use bae_model::{FrameRate, Time};
use bae_ui::widgets::{TimeDisplay, TimeFormat, supports_drop_frame};
use egui::{Align, Align2, Color32, CursorIcon, FontId, Id, Key, Rect, Sense, Ui};

fn format(rate: FrameRate) -> TimeFormat {
    let fps = rate.as_f64();
    TimeFormat {
        fps,
        display: TimeDisplay::Timecode,
        drop_frame: supports_drop_frame(fps),
    }
}

/// Hours with two digits, and semicolons where the count leaves numbers out so that it keeps
/// up with the clock (29.97 and 59.94 frames a second).
pub(crate) fn timecode(rate: FrameRate, t: Time) -> String {
    let text = format(rate).format(rate.time_to_frame(t));
    let (sign, text) = match text.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", text.as_str()),
    };
    let short = text.find([':', ';']) == Some(1);
    format!("{sign}{}{text}", if short { "0" } else { "" })
}

/// The time that is meant by `text`; with a sign so much later or earlier than `now`. `zero` is
/// the number of the first frame.
pub(crate) fn typed(rate: FrameRate, text: &str, now: Time, zero: Time) -> Option<Time> {
    let frames = format(rate).parse(text)?;
    let from = match text.trim().starts_with(['+', '-']) {
        true => rate.time_to_frame(now),
        false => -rate.time_to_frame(zero),
    };
    Some(rate.frame_to_time(from + frames))
}

/// Main-row digits do not start an edit. A keypad digit in the focused
/// timeline starts at the end of the new entry (PR-TIMELINE-048/049).
pub(super) fn keypad(ui: &Ui, id: Id) {
    if ui.ctx().text_edit_focused()
        || bae_ui::panel::modal_open(ui.ctx())
        || egui::Popup::is_any_open(ui.ctx())
        || !profile().gesture("timeline.timecode.numpad", "begin-entry")
    {
        return;
    }
    let digits = ui.input(|input| {
        input
            .events
            .iter()
            .filter_map(|event| {
                let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = event
                else {
                    return None;
                };
                if !modifiers.is_none() {
                    return None;
                }
                let (name, _, _) = bae_ui::keymap::NUMPAD.iter().find(|(_, k, _)| k == key)?;
                name.strip_prefix("Pad")?
                    .parse::<u8>()
                    .ok()
                    .and_then(|n| char::from_digit(n.into(), 10))
            })
            .collect::<String>()
    });
    if !digits.is_empty() {
        ui.data_mut(|d| d.insert_temp(id, (digits, false)));
    }
}

/// A time to be looked at, dragged to the side or, after a click, typed: the new one.
pub(crate) fn field(
    ui: &mut Ui,
    id: Id,
    (at, align): (Rect, Align),
    (font, color): (FontId, Color32),
    rate: FrameRate,
    (now, zero): (Time, Time),
) -> Option<Time> {
    let writing = ui.data(|d| d.get_temp::<(String, bool)>(id));
    if let Some((mut text, select)) = writing {
        let cancel = ui.input(|i| {
            (i.key_pressed(Key::Escape) && profile().gesture("timeline.timecode.escape", "cancel"))
                || (i.key_pressed(Key::Tab) && profile().gesture("timeline.timecode.tab", "cancel"))
        });
        let commit = ui.input(|i| i.key_pressed(Key::Enter))
            && profile().gesture("timeline.timecode.enter", "commit");
        let edit = egui::TextEdit::singleline(&mut text);
        let edit = edit.id(id.with("text")).font(font).horizontal_align(align);
        let r = ui.put(at, edit.margin(egui::Margin::ZERO));
        if !r.has_focus() && !r.lost_focus() {
            if select {
                bae_ui::dialog::select_all(ui.ctx(), r.id, &text);
            }
            r.request_focus();
        }
        if r.lost_focus() || cancel || commit {
            r.surrender_focus();
            ui.data_mut(|d| d.remove::<(String, bool)>(id));
            return typed(rate, &text, now, zero).filter(|_| !cancel);
        }
        ui.data_mut(|d| d.insert_temp(id, (text, false)));
        return None;
    }
    let text = timecode(rate, now + zero);
    let (place, anchor) = match align {
        Align::Max => (at.right_center(), Align2::RIGHT_CENTER),
        _ => (at.left_center(), Align2::LEFT_CENTER),
    };
    let drawn = ui.painter().text(place, anchor, &text, font, color);
    let r = ui.interact(
        drawn.intersect(at),
        id.with("time"),
        Sense::click_and_drag(),
    );
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::DragValue, true, &text));
    if r.hovered() || r.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
    }
    if r.clicked() {
        let select = profile().gesture("timeline.timecode.click", "select-all");
        ui.data_mut(|d| d.insert_temp(id, (text, select)));
        ui.ctx().request_repaint();
        return None;
    }
    // PR-TIMELINE-047 measures cumulative displacement, including the first drag event.
    let start = id.with("start");
    if r.drag_started() {
        ui.data_mut(|d| d.insert_temp(start, rate.time_to_frame(now)));
    }
    if !r.dragged() {
        return None;
    }
    let first = ui.data(|d| d.get_temp::<i64>(start))?;
    let gone = ui.input(|i| Some((i.pointer.interact_pos()? - i.pointer.press_origin()?).x))?;
    let step = if bae_ui::suite::leonardo::active(ui.ctx()) {
        3.0
    } else {
        profile()
            .measured("timeline.timecode.pixelsPerFrame")
            .unwrap_or(3.0) as f32
    };
    Some(rate.frame_to_time(first + (gone / step) as i64)).filter(|t| *t != now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_digits_and_semicolons() {
        let at = |num: u32, den: u32, frame: i64| {
            let rate = FrameRate { num, den };
            timecode(rate, rate.frame_to_time(frame))
        };
        assert_eq!(at(25, 1, 27 * 25 + 8), "00:00:27:08");
        assert_eq!(at(25, 1, 36_000 * 25), "10:00:00:00");
        assert_eq!(at(25, 1, -5), "-00:00:00:05");
        assert_eq!(at(24_000, 1001, 24), "00:00:01:00");
        // Of the first minute two numbers are left out.
        assert_eq!(at(30_000, 1001, 1799), "00;00;59;29");
        assert_eq!(at(30_000, 1001, 1800), "00;01;00;02");
    }
    #[test]
    fn what_is_typed() {
        let rate = FrameRate::FPS_25;
        let f = |n: i64| rate.frame_to_time(n);
        let go = |text: &str| typed(rate, text, f(100), Time::ZERO).map(|t| rate.time_to_frame(t));
        assert_eq!(go("00:00:10:05"), Some(255));
        assert_eq!(go("1005"), Some(255));
        assert_eq!(go("+10"), Some(110));
        assert_eq!(go("-1.00"), Some(75));
        assert_eq!((go(""), go("later")), (None, None));
        // Where the first frame is ten hours.
        let ten = typed(rate, "10:00:02:00", f(0), f(36_000 * 25));
        assert_eq!(ten, Some(f(50)));
    }
}
