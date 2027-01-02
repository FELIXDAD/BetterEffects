//! Each face owns its entry chord and optional per-page overrides. Absent
//! measurements use the host widget behavior and are never calibration data.
use crate::keymap::{Chord, Keymap};
use egui::{Context, Event};
use serde::Deserialize;
use std::{collections::BTreeMap, sync::LazyLock};

#[derive(Deserialize)]
pub struct Profile {
    switch_to: Chord,
    base: String,
    bindings: BTreeMap<String, BTreeMap<String, Chord>>,
    pointer: BTreeMap<String, String>,
    measurements: BTreeMap<String, Option<f64>>,
}

static PROFILES: LazyLock<[Profile; 6]> = LazyLock::new(|| {
    [
        include_str!("input/BetterEffects.json"),
        include_str!("input/BetterArtboard.json"),
        include_str!("input/BetterProduction.json"),
        include_str!("input/BetterPhotoStudio.json"),
        include_str!("input/BetterLeonardo.json"),
        include_str!("input/BetterBlend.json"),
    ]
    .map(|s| serde_json::from_str(s).expect("built-in input profile"))
});

pub fn profile(index: usize) -> &'static Profile {
    &PROFILES[index]
}

fn take(ctx: &Context, chord: &Chord) -> bool {
    ctx.input_mut(|i| {
        let mut pressed = false;
        i.events.retain(|event| {
            if let Event::Key {
                key,
                physical_key,
                pressed: true,
                modifiers,
                repeat,
                ..
            } = event
                && chord.matches(*key, *physical_key, *modifiers)
            {
                pressed |= !*repeat;
                false
            } else {
                true
            }
        });
        pressed
    })
}
pub(super) fn destination(ctx: &Context) -> Option<usize> {
    PROFILES.iter().position(|p| take(ctx, &p.switch_to))
}
impl Profile {
    pub(in crate::workbench) fn filter(&self, page: &str, base: &str, keys: &mut Keymap) {
        if base != self.base {
            return;
        }
        if let Some(own) = self.bindings.get(page) {
            keys.bindings
                .retain(|k| !own.values().any(|c| *c == k.chord));
        }
    }
    pub fn pressed(&self, ctx: &Context, action: &str) -> bool {
        if crate::panel::modal_open(ctx) || ctx.text_edit_focused() || egui::Popup::is_any_open(ctx)
        {
            return false;
        }
        super::workspace(ctx)
            .and_then(|page| self.bindings.get(&page))
            .and_then(|b| b.get(action))
            .is_some_and(|c| take(ctx, c))
    }
    pub fn gesture(&self, control: &str, operation: &str) -> bool {
        self.pointer.get(control).is_some_and(|s| s == operation)
    }
    pub fn measured(&self, name: &str) -> Option<f64> {
        self.measurements.get(name).copied().flatten()
    }
}
