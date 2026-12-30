//! What plug-ins bring that the program itself puts in its place: skins (`[[skin]]`), which the
//! interface offers beside its own, plug-ins, scripts and extension panels made for After Effects
//! (`[[ae_plugin]]`, `[[ae_script]]`, `[[ae_extension]]`), and fonts (`[[font]]`), which text uses
//! as if they were installed.

use std::sync::Arc;

use bae_plugin::PluginRuntime;
use bae_prefs::PrefsStore;
use bae_ui::skin::{PLUGGED_PREFIX, Skin};
use bae_ui_motion::scripts::{Plugged as Script, ScriptMenus};

/// Where all of that goes. (A program without a window has none of the places.)
pub struct Plugged {
    prefs: Arc<PrefsStore>,
    menus: Option<ScriptMenus>,
    extensions: Option<Arc<crate::cep::Finder>>,
    plug_ins: Option<bae_aex::Again>,
}

impl Plugged {
    pub fn new(app: &bae_app::App, prefs: &Arc<PrefsStore>) -> Self {
        Self {
            prefs: prefs.clone(),
            menus: app.resource::<ScriptMenus>().cloned(),
            extensions: app.resource::<Arc<crate::cep::Finder>>().cloned(),
            plug_ins: app.resource::<bae_aex::Again>().cloned(),
        }
    }

    /// What anything needs that is rendered, with a window or without: before the fonts and the
    /// plug-ins for After Effects are looked for.
    pub fn before_reading(runtime: &PluginRuntime) {
        bae_text::set_plugged_fonts(runtime.fonts());
        bae_aex::set_plugged_folders(runtime.ae_plugins());
    }

    /// Brings what is in the plug-ins that are loaded now, and takes away what is no more.
    pub fn follow(&self, runtime: &PluginRuntime) {
        skins(runtime, &self.prefs);
        if bae_text::set_plugged_fonts(runtime.fonts()) {
            bae_ui_motion::installed_fonts_changed();
        }
        if bae_aex::set_plugged_folders(runtime.ae_plugins())
            && let Some(again) = self.plug_ins.clone()
        {
            // (It reads the new ones, which can take seconds.)
            let thread = std::thread::Builder::new().name("bae-plugged".into());
            if let Err(error) = thread.spawn(move || again.search()) {
                tracing::warn!("the AE plug-ins that came with a plug-in are not read: {error}");
            }
        }
        if let Some(extensions) = &self.extensions {
            extensions.set_plugged(runtime.ae_extensions());
        }
        if let Some(menus) = &self.menus {
            let scripts = runtime.ae_scripts().into_iter().map(|file| Script {
                id: format!("{}/{}", file.plugin, file.id),
                name: file.name,
                path: file.path,
                panel: file.panel,
            });
            menus.set_plugged(scripts.collect());
        }
    }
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
