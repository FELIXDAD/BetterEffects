//! A session (including CEP) runs without a PanelContext. Keep the menu
//! bar's last actual enabled states and key equivalents for those calls.
use super::Desktop;
use bae_app::{Registry, RegistrySnapshot};
use bae_ui::{Chord, Keymap, MenuContext, MenuItemSpec, tr};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Default)]
pub(super) struct Commands {
    pub items: OnceLock<Arc<Registry<MenuItemSpec>>>,
    shown: Mutex<HashMap<String, Shown>>,
}

struct Shown {
    id: u32,
    enabled: bool,
    label: Option<String>,
    shortcut: Option<Chord>,
}

impl Desktop {
    /// Called only when the native menu changes, never by the script engine.
    pub fn menu_changed(
        &self,
        key: &str,
        item: &MenuItemSpec,
        enabled: bool,
        label: Option<String>,
        shortcut: Option<Chord>,
    ) {
        self.0.commands.shown.lock().unwrap().insert(
            key.to_owned(),
            Shown {
                id: item.script_id,
                enabled,
                label,
                shortcut,
            },
        );
    }
}

impl Commands {
    pub fn session(&self) -> Value {
        let Some(items) = self.items.get() else {
            return json!([]);
        };
        self.list(&items.snapshot(), None)
    }

    pub fn list(
        &self,
        items: &RegistrySnapshot<MenuItemSpec>,
        live: Option<(&MenuContext<'_>, &Keymap)>,
    ) -> Value {
        let tree = bae_ui::menu::build_menus_localized(items, crate::menus::WORKSPACE, &|t| {
            tr(t).to_owned()
        });
        let mut shown = self.shown.lock().unwrap();
        shown.retain(|key, row| items.get(key).is_some_and(|s| s.script_id == row.id));
        let mut rows = Vec::new();
        for (key, spec) in tree.items() {
            if !cfg!(target_os = "macos") && spec.path.first().is_some_and(|m| m == "App") {
                continue;
            }
            if let Some((cx, keys)) = live {
                shown.insert(
                    key.to_owned(),
                    Shown {
                        id: spec.script_id,
                        enabled: spec.is_enabled(cx),
                        label: spec.label(cx),
                        shortcut: keys.chord_for_invocation(&spec.invocation()).cloned(),
                    },
                );
            }
            let row = shown.get(key);
            let label = row
                .and_then(|r| r.label.as_deref())
                .unwrap_or_else(|| spec.display_title());
            let shortcut = row
                .and_then(|r| r.shortcut.as_ref())
                .map(ToString::to_string)
                .unwrap_or_default();
            rows.push(json!({
                "id": spec.script_id, "name": spec.title, "localizedName": label,
                "path": spec.path, "shortcut": shortcut, "enabled": row.is_some_and(|r| r.enabled),
            }));
        }
        Value::Array(rows)
    }

    pub fn named(&self, name: &str) -> Option<u32> {
        let items = self.items.get()?.snapshot();
        let shown = self.shown.lock().unwrap();
        items.iter().find_map(|e| {
            let spec = e.item();
            let label = shown
                .get(e.id().as_ref())
                .filter(|row| row.id == spec.script_id)
                .and_then(|row| row.label.as_deref());
            (!spec.is_placeholder
                && (name == spec.title || name == spec.display_title() || label == Some(name)))
            .then_some(spec.script_id)
        })
    }

    /// Consult the registry again so unloading a plug-in invalidates its id.
    pub fn registered(&self, id: u64) -> Option<(Arc<MenuItemSpec>, bool)> {
        let items = self.items.get()?.snapshot();
        let entry = items
            .iter()
            .find(|e| u64::from(e.item().script_id) == id && !e.item().is_placeholder)?;
        let shown = self.shown.lock().unwrap();
        let enabled = shown
            .get(entry.id().as_ref())
            .is_some_and(|row| u64::from(row.id) == id && row.enabled);
        Some((entry.item().clone(), enabled))
    }
}
