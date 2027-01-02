//! What the user decided about plug-ins, from one start to the next.

pub use bae_prefs::plugin::Local;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

/// The immutable schema of an installed package and its current overrides.
#[derive(Debug)]
pub struct Controls {
    /// The editor is the only writer. Scripts and panels receive snapshots.
    pub local: Arc<Local>,
    items: Vec<Value>,
}

impl Controls {
    /// Project-supplied scripts get defaults, even for an installed id.
    pub fn new(dir: Option<&Path>, manifest: &crate::PluginManifest) -> Self {
        Self {
            local: dir
                .map(|d| Local::open(d, &manifest.plugin.id))
                .unwrap_or_default(),
            items: manifest.settings.clone(),
        }
    }

    /// Keep obsolete keys on disk, but never expose them or host-only keys.
    pub fn values(&self) -> Value {
        let mut values = Value::Object(Default::default());
        for item in &self.items {
            let key = item["key"].as_str().unwrap();
            let saved = self.local.get(key);
            values[key] = if crate::manifest::valid_setting_value(item, &saved) {
                saved
            } else {
                item["default"].clone()
            };
        }
        values
    }
}

use bae_platform::settings::{SettingsFile, VersionedSettings};
use serde::{Deserialize, Serialize};

/// `plugins.json` beside the preferences.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PluginSettings {
    /// Plug-ins that are there and are not loaded, by id (whatever the version).
    pub disabled: BTreeSet<String>,
    /// Plug-ins the user has at the top of what is installed, by id.
    pub pinned: BTreeSet<String>,
    /// How long their effects take ([`crate::trial::Outcome`]).
    pub tried: BTreeMap<String, String>,
}

impl VersionedSettings for PluginSettings {
    const KIND: &'static str = "plugins";
    const VERSION: u32 = 1;
}

impl PluginSettings {
    /// The file, `config` being where the settings are.
    pub fn file(config: &Path) -> SettingsFile<Self> {
        SettingsFile::new(config.join("plugins.json"))
    }

    /// Whether BAE switched the plug-in `id` off: an effect of it is too slow for the graphics
    /// card, and nobody wanted it back.
    pub fn too_slow(&self, id: &str) -> bool {
        self.disabled.contains(id) && crate::trial::failed(&self.tried, id)
    }

    /// The plug-in `id` is at the top from now on, or not any more.
    pub fn pin(file: &SettingsFile<Self>, id: &str, pinned: bool) -> std::io::Result<()> {
        crate::trial::change(file, |settings| {
            if pinned {
                settings.pinned.insert(id.to_owned());
            } else {
                settings.pinned.remove(id);
            }
        })
    }

    /// Whether the plug-in `id` is loaded from now on. One that was too slow is tried again when
    /// it is wanted again. `false`: it was so.
    pub fn enable(file: &SettingsFile<Self>, id: &str, enabled: bool) -> std::io::Result<bool> {
        let mut changed = false;
        crate::trial::change(file, |settings| {
            changed = match enabled {
                true => settings.disabled.remove(id),
                false => settings.disabled.insert(id.to_owned()),
            };
            if enabled {
                crate::trial::forget(&mut settings.tried, id);
            }
        })?;
        Ok(changed)
    }
}
