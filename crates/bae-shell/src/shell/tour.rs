//! Opt-in window capture aid. Only the preview-tour build reads input for its own window.
//! Events enter egui normally and never touch the desktop pointer or another application.
use egui::{Context, Event, Key, RawInput};
use std::time::Duration;

pub(super) fn active() -> bool {
    bae_platform::is_suite() && std::env::var_os("BETTER_TOUR").is_some()
}

pub(super) fn drive(ctx: &Context, input: &mut RawInput) {
    let Some(file) = std::env::var_os("BETTER_TOUR") else {
        return;
    };
    ctx.request_repaint_after(Duration::from_millis(32));
    let Ok(line) = std::fs::read_to_string(file) else {
        return;
    };
    let id = egui::Id::new("preview.tour");
    if ctx.data_mut(|d| {
        let last = d.get_temp_mut_or_default::<String>(id);
        if *last == line {
            return true;
        }
        *last = line.clone();
        false
    }) {
        return;
    }
    input.focused = true;
    input
        .events
        .push(Event::ModifiersChanged(Default::default()));
    let mut it = line.split_whitespace().skip(1);
    let Some(word) = it.next() else { return };
    eprintln!("input {line} viewport {:?}", ctx.content_rect());
    if matches!(word, "click" | "move" | "down" | "up") {
        let mut next = || {
            it.next()
                .and_then(|s| s.parse::<f32>().ok())
                .unwrap_or_default()
        };
        let pos = egui::pos2(next(), next());
        input.events.push(Event::PointerMoved(pos));
        if word != "move" {
            for pressed in [true, false] {
                if (word == "up" && pressed) || (word == "down" && !pressed) {
                    continue;
                }
                input.events.push(Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                });
            }
        }
        return;
    }
    let mut modifiers = egui::Modifiers::NONE;
    let key = if let Some(key) = Key::from_name(word) {
        key
    } else if let Ok(chord) = bae_ui::keymap::Chord::parse(word) {
        modifiers.alt = chord.alt;
        modifiers.command = chord.command;
        modifiers.ctrl = chord.command && !cfg!(target_os = "macos");
        modifiers.mac_cmd = chord.command && cfg!(target_os = "macos");
        modifiers.shift = chord.shift;
        chord.key
    } else {
        return;
    };
    if word.len() == 1 && word.as_bytes()[0].is_ascii_digit() {
        modifiers = egui::Modifiers::COMMAND | egui::Modifiers::ALT;
        modifiers.mac_cmd = cfg!(target_os = "macos");
    }
    input.events.push(Event::ModifiersChanged(modifiers));
    for pressed in [true, false] {
        input.events.push(Event::Key {
            key,
            physical_key: Some(key),
            pressed,
            repeat: false,
            modifiers,
        });
    }
}
