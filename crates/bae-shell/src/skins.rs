//! Skins a plug-in offers. The selected skin loads before the first frame.
//! The picker reads the remaining files on the skin-card worker.
use bae_plugin::PluginRuntime;
use bae_ui::skin::{PLUGGED_PREFIX, PluggedFile, set_plugged_files};

pub fn from_plug_ins(runtime: &PluginRuntime) {
    set_plugged_files(
        runtime
            .skins()
            .into_iter()
            .map(|file| {
                let id = format!("{PLUGGED_PREFIX}{}/{}", file.plugin, file.id);
                PluggedFile {
                    id,
                    name: file.name,
                    path: file.path,
                    pickers: file.skin_pickers,
                }
            })
            .collect(),
    );
}

#[cfg(test)]
mod tests;
