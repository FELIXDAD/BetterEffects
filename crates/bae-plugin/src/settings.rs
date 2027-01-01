//! What the user decided about plug-ins, from one start to the next.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use bae_platform::settings::{SettingsFile, VersionedSettings};
use serde::{Deserialize, Serialize};

/// `plugins.json` beside the preferences.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PluginSettings {
    /// Plug-ins that are there and are not loaded, by id (whatever the version).
    pub disabled: BTreeSet<String>,
    /// Disabled JSX files, including ScriptUI panels.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub scripts: BTreeSet<PathBuf>,
    /// Disabled CEP extension IDs, independent of the bundle version.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub extensions: BTreeSet<String>,
    /// Automatically discovered AE and CEP roots the user removed.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub excluded_folders: BTreeSet<PathBuf>,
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

    /// Whether the plug-in `id` is loaded from now on. One that was too slow is tried again when
    /// it is wanted again. `false`: it was so.
    pub fn enable(file: &SettingsFile<Self>, id: &str, enabled: bool) -> std::io::Result<bool> {
        let mut changed = false;
        Self::update(file, |settings| changed = settings.set_enabled(id, enabled))?;
        Ok(changed)
    }

    /// Apply only edits made in Preferences, preserving market and trial changes.
    pub fn update(file: &SettingsFile<Self>, edit: impl FnOnce(&mut Self)) -> std::io::Result<()> {
        crate::trial::change(file, edit)
    }

    /// Apply a package choice to this snapshot. Returns whether the disabled set changed.
    pub fn set_enabled(&mut self, id: &str, enabled: bool) -> bool {
        if enabled {
            crate::trial::forget(&mut self.tried, id);
            self.disabled.remove(id)
        } else {
            self.disabled.insert(id.to_owned())
        }
    }
}
