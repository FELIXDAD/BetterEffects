//! Skins that plug-ins bring (`[[skin]]`): the interface offers them beside its own.

use bae_plugin::PluginRuntime;
use bae_prefs::PrefsStore;
use bae_ui::skin::{PLUGGED_PREFIX, Skin};

/// The interface has the skins of the plug-ins that are loaded now, and no others; the one that was
/// chosen is worn, or the classic appearance when its plug-in is gone.
pub fn from_plug_ins(runtime: &PluginRuntime, prefs: &PrefsStore) {
    let skins = runtime.skins().into_iter().filter_map(|file| {
        let id = format!("{PLUGGED_PREFIX}{}/{}", file.plugin, file.id);
        let text = std::fs::read_to_string(&file.path).map_err(|e| e.to_string());
        let skin = text.and_then(|text| Skin::from_toml(&id, &text).map_err(|e| e.to_string()));
        match skin {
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
    bae_ui::theme::set_skin(bae_ui::skin::selected(&prefs.current()));
}
