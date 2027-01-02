//! Each face owns its entry chord and optional per-page overrides. Absent
//! measurements use the host widget behavior and are never calibration data.
use crate::keymap::{Binding, Chord, Keymap};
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
    #[serde(default)]
    commands: Vec<CommandKey>,
}

/// Rows without a confirmed key or without a matching panel remain documentation.
/// In particular, a key observed on a different page must not become a global shortcut.
#[derive(Deserialize)]
struct CommandKey {
    page: Option<String>,
    key: Option<Chord>,
    action: Option<String>,
    /// Dispatched by a concrete control that owns the input (for example a node graph).
    #[serde(default)]
    local: bool,
    /// An assigned key without an implementation must not fall through to the base editor.
    #[serde(default)]
    reserved: bool,
    #[serde(default)]
    params: serde_json::Value,
    when: Option<String>,
}

impl CommandKey {
    fn applies(&self, page: &str) -> bool {
        self.page.as_deref().is_none_or(|p| p == page)
    }

    fn binding(&self, page: &str) -> Option<Binding> {
        if self.local || !self.applies(page) {
            return None;
        }
        let action = self.action.as_ref()?;
        let params = if action == crate::action::ids::NOTICE {
            serde_json::json!({"text":crate::tr("Not implemented yet.")})
        } else {
            self.params.clone()
        };
        Some(Binding {
            chord: self.key?,
            action: action.clone(),
            params,
            when: self.when.clone(),
        })
    }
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
        // A viewport shortcut is also reserved outside its panel. Otherwise
        // hovering Properties and pressing G would activate the AE pen tool.
        let own = self
            .bindings
            .get(page)
            .or_else(|| self.bindings.get("viewport"))
            .filter(|_| base == self.base);
        if base == self.base && !self.commands.is_empty() {
            let mapped: Vec<_> = self
                .commands
                .iter()
                .filter_map(|row| row.binding(page))
                .collect();
            // The base and this workspace may share an editor, but the base key
            // for a remapped action must not survive alongside the new chord.
            keys.bindings.retain(|old| {
                !self.commands.iter().any(|row| {
                    (row.local || row.reserved)
                        && row.applies(page)
                        && row.key == Some(old.chord)
                        && (row.when.is_none() || old.when.is_none() || row.when == old.when)
                }) && !mapped.iter().any(|b| {
                    (b.when.is_none() || b.when == old.when)
                        && (b.chord == old.chord
                            || (b.action == old.action && b.params == old.params))
                })
            });
            keys.bindings.extend(mapped);
        }
        keys.bindings.retain(|k| {
            !PROFILES.iter().any(|p| p.switch_to == k.chord)
                && (k.when.is_some() || !own.is_some_and(|b| b.values().any(|c| *c == k.chord)))
        });
    }
    pub(super) fn uses_alt(&self, page: &str, key: egui::Key) -> bool {
        self.bindings.get(page).is_some_and(|b| {
            b.values()
                .any(|chord| chord.matches(key, None, egui::Modifiers::ALT))
        }) || self.commands.iter().any(|row| {
            row.key
                .is_some_and(|c| c.matches(key, None, egui::Modifiers::ALT))
                && (row.action.is_some() || row.reserved)
                && row.page.as_deref().is_none_or(|p| p == page)
        })
    }
    pub(super) fn destination_label(&self) -> String {
        self.switch_to.display()
    }
    pub fn hint(&self, ctx: &Context, action: &str, title: &str) -> String {
        super::workspace(ctx)
            .and_then(|page| self.bindings.get(&page))
            .and_then(|b| b.get(action))
            .map_or_else(|| title.to_owned(), |c| format!("{title}  {}", c.display()))
    }
    pub fn pressed(&self, ctx: &Context, action: &str) -> bool {
        if crate::panel::modal_open(ctx) || ctx.text_edit_focused() || egui::Popup::is_any_open(ctx)
        {
            return false;
        }
        let Some(page) = super::workspace(ctx) else {
            return false;
        };
        let chord = self
            .bindings
            .get(&page)
            .and_then(|b| b.get(action))
            .copied()
            .or_else(|| {
                self.commands
                    .iter()
                    .find(|row| {
                        row.local && row.applies(&page) && row.action.as_deref() == Some(action)
                    })
                    .and_then(|row| row.key)
            });
        chord.is_some_and(|c| take(ctx, &c))
    }
    /// A modal tool consumes events in their original order, before global
    /// bindings. Its own context can be narrower than a workspace or page.
    pub fn tool_binding(
        &self,
        context: &str,
        key: egui::Key,
        modifiers: egui::Modifiers,
    ) -> Option<&str> {
        self.bindings
            .get(context)?
            .iter()
            .find_map(|(name, chord)| {
                (chord.key == key
                    && chord.shift == modifiers.shift
                    && chord.alt == modifiers.alt
                    && (chord.command || chord.mac_ctrl)
                        == (modifiers.command || modifiers.ctrl || modifiers.mac_cmd))
                    .then_some(name.as_str())
            })
    }

    /// Resolve a shortcut without consuming the event. Standard keymaps
    /// retain focus rules, command parameters and user overrides.
    pub fn binding(&self, page: &str, action: &str) -> Option<Chord> {
        self.bindings.get(page)?.get(action).copied()
    }
    pub fn gesture(&self, control: &str, operation: &str) -> bool {
        self.pointer.get(control).is_some_and(|s| s == operation)
    }
    pub fn measured(&self, name: &str) -> Option<f64> {
        self.measurements.get(name).copied().flatten()
    }
}
