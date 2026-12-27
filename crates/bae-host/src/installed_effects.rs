//! Which of the installed effects are switched off (Effect ▸ Manage Effects…): a user
//! preference, applied before the first project opens.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use bae_app::App;
use bae_model::{ColdSort as _, EffectDef};
use bae_platform::settings::{SettingsFile, VersionedSettings};
use serde::{Deserialize, Serialize};

/// The match names of the effects that do not load.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Disabled(pub BTreeSet<String>);

impl VersionedSettings for Disabled {
    const KIND: &'static str = "disabled-effects";
    const VERSION: u32 = 1;
}

#[derive(Debug)]
pub struct InstalledEffect {
    pub def: Arc<EffectDef>,
    pub location: Option<PathBuf>,
}

/// What was installed when the program started, by name.
#[derive(Debug)]
pub struct Installed {
    pub rows: Vec<InstalledEffect>,
    pub at_start: Disabled,
    pub next_start: Mutex<Disabled>,
    pub file: SettingsFile<Disabled>,
}

impl Installed {
    pub fn location(&self, match_name: &str) -> Option<&Path> {
        self.rows
            .iter()
            .find(|row| row.def.match_name == match_name)?
            .location
            .as_deref()
    }

    pub fn disabled(&self, name: &str) -> bool {
        self.at_start.0.contains(name)
    }
}

/// Snapshots the installed effects (the resource [`Installed`]), then withdraws the
/// definitions and render kernels of the disabled ones.
pub fn configure(app: &mut App, packages: HashMap<String, PathBuf>) {
    let Some(dirs) = app.resource::<bae_platform::AppDirs>() else {
        return;
    };
    let file = SettingsFile::<Disabled>::new(dirs.config_file("disabled-effects.json"));
    let disabled = file.load().value;
    let defs = app.registry::<EffectDef>();
    let kernels = app.registry::<dyn bae_render::Effect>();
    let binary = std::env::current_exe().ok();
    let mut rows = Vec::new();
    for entry in defs.snapshot().iter() {
        let def = entry.item().clone();
        let location = match &def.plugin {
            Some(p) => packages.get(&p.id).cloned(),
            None => binary.clone(),
        };
        if disabled.0.contains(&def.match_name) {
            defs.unregister(entry.id());
            kernels.unregister(entry.id());
        }
        rows.push(InstalledEffect { def, location });
    }
    rows.cold_sort_by(|a, b| a.def.name.cmp(&b.def.name));
    app.insert_resource(Installed {
        rows,
        next_start: Mutex::new(disabled.clone()),
        at_start: disabled,
        file,
    });
}
