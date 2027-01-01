//! Skins that plug-ins bring (`[[skin]]`): the interface offers them beside its own.

use bae_plugin::PluginRuntime;
use bae_ui::skin::{PLUGGED_PREFIX, Skin};

/// Register the available skins. The shell selects a profile after checking for recovery.
pub fn from_plug_ins(runtime: &PluginRuntime) {
    let skins = runtime.skins().into_iter().filter_map(|file| {
        let id = format!("{PLUGGED_PREFIX}{}/{}", file.plugin, file.id);
        match Skin::from_path(&id, &file.path) {
            // (It is called what the plug-in calls it, in the user's language.)
            Ok(skin) => Some(Skin {
                name: file.name,
                name_zh: String::new(),
                ..skin
            }),
            Err(error) => {
                tracing::warn!("skin {id}: {error}");
                None
            }
        }
    });
    bae_ui::skin::set_plugged(skins.collect());
}
