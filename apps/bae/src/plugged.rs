//! What plug-ins bring that the program itself puts in its place: skins (`[[skin]]`), which the
//! interface offers beside its own, scripts and extension panels made for After Effects
//! (`[[ae_script]]`, `[[ae_extension]]`), which are in the menus, and fonts (`[[font]]`), which text uses as if they were installed.

use bae_plugin::PluginRuntime;
use bae_prefs::PrefsStore;
use bae_ui::skin::{PLUGGED_PREFIX, Skin};
use bae_ui_motion::scripts::{Plugged, ScriptMenus};

/// Brings what is in the plug-ins that are loaded now, and takes away what is no more.
pub fn follow(
    runtime: &PluginRuntime,
    prefs: &PrefsStore,
    menus: Option<&ScriptMenus>,
    extensions: Option<&crate::cep::Finder>,
) {
    skins(runtime, prefs);
    if let Some(extensions) = extensions {
        extensions.set_plugged(runtime.ae_extensions());
    }
    if bae_text::set_plugged_fonts(runtime.fonts()) {
        bae_ui_motion::installed_fonts_changed();
    }
    let Some(menus) = menus else {
        return;
    };
    let scripts = runtime.ae_scripts().into_iter().map(|file| Plugged {
        id: format!("{}/{}", file.plugin, file.id),
        name: file.name,
        path: file.path,
        panel: file.panel,
    });
    menus.set_plugged(scripts.collect());
}

/// The interface has the skins of the plug-ins that are loaded now, and no others; the one that was
/// chosen is worn, or AE's look when its plug-in is gone.
fn skins(runtime: &PluginRuntime, prefs: &PrefsStore) {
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
