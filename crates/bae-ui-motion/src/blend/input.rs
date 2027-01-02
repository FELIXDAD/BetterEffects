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
pub(super) fn profile() -> &'static bae_ui::suite::input::Profile {
    bae_ui::suite::input::profile(5)
}

fn action(name: &str) -> Option<Action> {
    Some(match name {
        "camera" => Camera,
        "front" => Axis(Front),
        "right" => Axis(Right),
        "top" => Axis(Top),
        "back" => Axis(Back),
        "left" => Axis(Left),
        "bottom" => Axis(Bottom),
        "orbit_down" => Orbit(0, -1),
        "orbit_left" => Orbit(-1, 0),
        "orbit_right" => Orbit(1, 0),
        "orbit_up" => Orbit(0, 1),
        "pan_down" => Pan(0, -1),
        "pan_left" => Pan(-1, 0),
        "pan_right" => Pan(1, 0),
        "pan_up" => Pan(0, 1),
        "projection" => Projection,
        "opposite" => Opposite,
        "frame" | "frame_all" => Frame,
        "zoom_in" | "zoom_in_alt" => Zoom(1),
        "zoom_out" | "zoom_out_alt" => Zoom(-1),
        "grab" => Grab,
        "rotate" => Rotate,
        "scale" => Scale,
        "edit" => Edit,
        "select_all" => SelectAll,
        "deselect" => Deselect,
        "invert" => Invert,
        "box" => Box,
        "x" => Lock(0),
        "y" => Lock(1),
        "z" => Lock(2),
        "yz" => Plane(0),
        "xz" => Plane(1),
        "xy" => Plane(2),
        "confirm" => Confirm,
        "cancel" => Cancel,
        "erase" => Erase,
        "decimal" | "comma" | "keypad_decimal" => Character('.'),
        "minus" | "keypad_minus" => Character('-'),
        _ => return None,
    })
}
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
pub(super) fn motion(m: Modifiers) -> Option<Motion> {
    let control = match mods(m) {
        NONE => "middle",
        SHIFT => "shift_middle",
        CTRL => "ctrl_middle",
        _ => return None,
    };
    [
        ("orbit", Motion::Orbit),
        ("pan", Motion::Pan),
        ("zoom", Motion::Zoom),
    ]
    .into_iter()
    .find_map(|(op, motion)| profile().gesture(control, op).then_some(motion))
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
    let context = if modal { "transform" } else { "viewport" };
    action(profile().tool_binding(context, key, m)?)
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
                } if modal && profile().gesture("transform_primary", "confirm") => Confirm,
                Event::PointerButton {
                    pressed: true,
                    button: PointerButton::Secondary,
                    ..
                } if modal && profile().gesture("transform_secondary", "cancel") => Cancel,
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
