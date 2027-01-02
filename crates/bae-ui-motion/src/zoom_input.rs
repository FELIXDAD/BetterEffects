//! Magnification input, before egui spreads a scroll over several frames.
use egui::{Event, InputState};
#[cfg(all(test, target_os = "macos"))]
use egui::{MouseWheelUnit, TouchPhase};

/// Native pinches only. egui's zoom_delta also includes Cmd+wheel.
pub(crate) fn pinch(input: &InputState) -> f32 {
    input
        .events
        .iter()
        .filter_map(|e| match e {
            Event::Zoom(f) => Some(*f),
            _ => None,
        })
        .product()
}

#[cfg(all(test, target_os = "macos"))]
pub(crate) fn pan_then_zoom(
    key: egui::Modifiers,
) -> impl Iterator<Item = (Event, egui::Modifiers)> {
    use egui::{
        Modifiers,
        TouchPhase::{End, Move, Start},
    };
    [
        (Start, Modifiers::NONE),
        (Move, Modifiers::NONE),
        (End, Modifiers::NONE),
        (Start, Modifiers::NONE),
        (Move, key),
        (End, key),
    ]
    .into_iter()
    .map(|(phase, modifiers)| {
        (
            Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: egui::vec2(0., if phase == Move { 10. } else { 0. }),
                phase,
                modifiers,
            },
            modifiers,
        )
    })
}

#[cfg(all(test, target_os = "macos"))]
pub(crate) fn gestures() -> impl Iterator<Item = (MouseWheelUnit, f32, TouchPhase, f32)> {
    use MouseWheelUnit::{Line, Point};
    use TouchPhase::{End, Move, Start};
    [
        (Line, 0.05, Move, 1.),
        (Line, 25., Move, 1.),
        (Point, 600., Move, 1.),
        (Point, 0.5, Start, 0.01),
        (Point, 0.5, Move, 0.01),
        (Point, -0.5, Move, -0.01),
        (Point, 300., Move, 6.),
        (Point, 0., End, 0.),
        (Point, 25., Start, 0.),
        (Point, 200., Move, 0.),
        (Point, 5., End, 0.),
        (Point, -50., Start, -1.),
    ]
    .into_iter()
}
