//! Subset of the Blender 5.1 factory map exported in reference/blender-panels,
//! docs/reference/blender/shortcuts.json. The shell represents the keypad
//! with F21..F35, including on keyboards that also have a number row.
use bae_render::camera::OrthoView;
use egui::{Context, Event, Id, Key, Modifiers, PointerButton, Rect};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Axis(OrthoView),
    Orbit(i8, i8),
    Pan(i8, i8),
    Opposite,
    Camera,
    Projection,
    Zoom(i8),
    Frame,
    Grab,
    Rotate,
    Scale,
    Edit,
    SelectAll,
    Deselect,
    Invert,
    Box,
    Plane(usize),
    Lock(usize),
    Confirm,
    Cancel,
    Character(char),
    Erase,
}

use Action::*;
use Key::*;
use OrthoView::*;
const NONE: u8 = 0;
const SHIFT: u8 = 1;
const CTRL: u8 = 2;
const ALT: u8 = 4;
fn mods(m: Modifiers) -> u8 {
    (u8::from(m.shift) * SHIFT)
        | (u8::from(m.ctrl || m.command || m.mac_cmd) * CTRL)
        | (u8::from(m.alt) * ALT)
}
const VIEW: &[(Key, u8, Action)] = &[
    (F26, NONE, Camera),
    (F27, NONE, Axis(Front)),
    (F29, NONE, Axis(Right)),
    (F33, NONE, Axis(Top)),
    (F27, CTRL, Axis(Back)),
    (F29, CTRL, Axis(Left)),
    (F33, CTRL, Axis(Bottom)),
    (F28, NONE, Orbit(0, -1)),
    (F30, NONE, Orbit(-1, 0)),
    (F32, NONE, Orbit(1, 0)),
    (F34, NONE, Orbit(0, 1)),
    (F28, CTRL, Pan(0, -1)),
    (F30, CTRL, Pan(-1, 0)),
    (F32, CTRL, Pan(1, 0)),
    (F34, CTRL, Pan(0, 1)),
    (F31, NONE, Projection),
    (F35, NONE, Opposite),
    (F25, NONE, Frame),
    (F25, CTRL, Frame),
    (F23, NONE, Zoom(1)),
    (F24, NONE, Zoom(-1)),
    (Equals, CTRL, Zoom(1)),
    (Minus, CTRL, Zoom(-1)),
    (G, NONE, Grab),
    (R, NONE, Rotate),
    (S, NONE, Scale),
    (Tab, NONE, Edit),
    (A, NONE, SelectAll),
    (A, ALT, Deselect),
    (I, CTRL, Invert),
    (B, NONE, Box),
];
const TRANSFORM: &[(Key, u8, Action)] = &[
    (X, NONE, Lock(0)),
    (Y, NONE, Lock(1)),
    (Z, NONE, Lock(2)),
    (X, SHIFT, Plane(0)),
    (Y, SHIFT, Plane(1)),
    (Z, SHIFT, Plane(2)),
    (G, NONE, Grab),
    (R, NONE, Rotate),
    (S, NONE, Scale),
    (Enter, NONE, Confirm),
    (Escape, NONE, Cancel),
    (Backspace, NONE, Erase),
    (Period, NONE, Character('.')),
    (Comma, NONE, Character('.')),
    (F25, NONE, Character('.')),
    (Minus, NONE, Character('-')),
    (F24, NONE, Character('-')),
];
const DIGITS: [[Key; 10]; 2] = [
    [Num0, Num1, Num2, Num3, Num4, Num5, Num6, Num7, Num8, Num9],
    [F26, F27, F28, F29, F30, F31, F32, F33, F34, F35],
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Motion {
    Orbit,
    Pan,
    Zoom,
}
const MIDDLE: &[(u8, Motion)] = &[
    (NONE, Motion::Orbit),
    (SHIFT, Motion::Pan),
    (CTRL, Motion::Zoom),
];
pub(super) fn motion(m: Modifiers) -> Option<Motion> {
    MIDDLE.iter().find(|(k, _)| mods(m) == *k).map(|p| p.1)
}

pub(super) fn hovered(ctx: &Context) -> bool {
    let area = ctx.data(|d| d.get_temp::<Rect>(Id::new("blend.body")));
    ctx.pointer_hover_pos()
        .zip(area)
        .is_some_and(|(pos, r)| r.contains(pos))
}

fn binding(key: Key, m: Modifiers, modal: bool) -> Option<Action> {
    let modifiers = mods(m);
    if modal && modifiers == NONE {
        for digits in DIGITS {
            if let Some(i) = digits.iter().position(|k| *k == key) {
                return Some(Character((b'0' + i as u8) as char));
            }
        }
    }
    let table = if modal { TRANSFORM } else { VIEW };
    table
        .iter()
        .find(|(k, mask, _)| *k == key && *mask == modifiers)
        .map(|p| p.2)
}

/// Process events in arrival order. Key repeats repeat navigation and digits
/// but must not restart a transform. Remove only keys the viewport owns.
pub(super) fn actions(ctx: &Context, mut modal: bool) -> Vec<Action> {
    let mut out = Vec::new();
    ctx.input_mut(|input| {
        input.events.retain(|e| {
            let action = match *e {
                Event::Key {
                    key,
                    modifiers,
                    pressed: true,
                    repeat,
                    ..
                } => {
                    let Some(action) = binding(key, modifiers, modal) else {
                        return true;
                    };
                    if repeat
                        && !matches!(action, Orbit(..) | Pan(..) | Zoom(_) | Character(_) | Erase)
                    {
                        return false;
                    }
                    action
                }
                Event::PointerButton {
                    pressed: true,
                    button: PointerButton::Primary,
                    ..
                } if modal => Confirm,
                Event::PointerButton {
                    pressed: true,
                    button: PointerButton::Secondary,
                    ..
                } if modal => Cancel,
                _ => return true,
            };
            match action {
                Grab | Rotate | Scale => modal = true,
                Confirm | Cancel => modal = false,
                _ => {}
            }
            out.push(action);
            false
        })
    });
    if out.contains(&Edit) {
        // egui schedules Tab traversal from raw input before this pass.
        ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keypad_and_number_row_have_distinct_owners() {
        assert_eq!(binding(F27, Modifiers::NONE, false), Some(Axis(Front)));
        assert_eq!(binding(F27, Modifiers::CTRL, false), Some(Axis(Back)));
        assert_eq!(binding(Num1, Modifiers::NONE, false), None);
        for key in [F27, Num1] {
            assert_eq!(binding(key, Modifiers::NONE, true), Some(Character('1')));
        }
        assert_eq!(binding(Z, Modifiers::SHIFT, true), Some(Plane(2)));
        assert_eq!(binding(S, Modifiers::COMMAND, false), None);
    }
}
