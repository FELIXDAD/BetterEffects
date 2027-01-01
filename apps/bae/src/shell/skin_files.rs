//! Durable, app-owned copies of the resources used by custom skins.
//! Only the digest from the user's preferences is used as a path component.
use bae_platform::AppDirs;
use bae_prefs::Preferences;
use bae_ui::skin::Skin;
use std::io;
use std::path::PathBuf;

fn location(dirs: &AppDirs, key: &str) -> PathBuf {
    dirs.data.join("Skins").join(format!("{key}.zip"))
}

pub(super) fn restore(dirs: Option<&AppDirs>, prefs: &Preferences) {
    let Some(dirs) = dirs else { return };
    for (id, value) in prefs.custom_skins() {
        let Some(key) = Skin::resource_key(value) else {
            continue;
        };
        match Skin::from_path(id, &location(dirs, key)) {
            Ok(skin) if skin.keep_resources().as_deref() == Some(key) => {}
            Ok(_) => tracing::warn!("resource mismatch for {id}"),
            Err(error) => tracing::warn!("could not restore skin {id}: {error}"),
        }
    }
}

pub(crate) fn save(dirs: Option<&AppDirs>, prefs: &Preferences) -> io::Result<()> {
    let Some(dirs) = dirs else { return Ok(()) };
    for (id, value) in prefs.custom_skins() {
        let Some(key) = Skin::resource_key(value) else {
            continue;
        };
        let path = location(dirs, key);
        if path.is_file() {
            continue;
        }
        // Unavailable old copies must not prevent a user from recovering.
        let Ok(skin) = Skin::from_json(id, value) else {
            continue;
        };
        let archive = skin.export_bytes().map_err(io::Error::other)?;
        bae_platform::settings::write_atomic(&path, &archive)?;
    }
    Ok(())
}
