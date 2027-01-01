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

use super::{Proxy, Shell, UserEvent};
use std::path::Path;
use std::sync::{Arc, Weak};
use std::time::{Duration, SystemTime};

/// The shell owns the only strong reference. Opening another file or
/// shutting down retires the old observer and any queued results.
pub(super) struct Watch {
    token: Arc<()>,
    last: Option<serde_json::Value>,
}

#[derive(Debug)]
pub(super) struct Loaded {
    token: Weak<()>,
    result: Result<Box<Skin>, String>,
}

fn stamp(paths: &[PathBuf]) -> Vec<Option<(SystemTime, u64)>> {
    paths
        .iter()
        .map(|p| {
            let metadata = p.symlink_metadata().ok()?;
            Some((metadata.modified().ok()?, metadata.len()))
        })
        .collect()
}

fn sources(path: &Path, skin: &Skin) -> Vec<PathBuf> {
    let mut list = vec![path.to_owned()];
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
        && let Some(root) = path.parent()
    {
        list.extend(skin.resources.files.keys().map(|name| root.join(name)));
    }
    list
}

impl Watch {
    pub(super) fn start(proxy: Proxy, id: String, path: PathBuf) -> io::Result<Self> {
        let watch = Self {
            token: Arc::new(()),
            last: None,
        };
        let token = Arc::downgrade(&watch.token);
        std::thread::Builder::new()
            .name("skin source".into())
            .spawn(move || {
                let mut paths = vec![path.clone()];
                let mut seen = Vec::new();
                while token.strong_count() > 0 {
                    let current = stamp(&paths);
                    if current != seen {
                        // A save may replace the file in several steps.
                        if !seen.is_empty() {
                            std::thread::sleep(Duration::from_millis(100));
                            if current != stamp(&paths) {
                                continue;
                            }
                        }
                        let result = Skin::from_path(&id, &path).map(Box::new);
                        if let Ok(skin) = &result {
                            paths = sources(&path, skin);
                        }
                        let after = stamp(&paths);
                        if after.first() != current.first() {
                            continue;
                        }
                        seen = after;
                        if proxy
                            .send_event(UserEvent::SkinFile(Loaded {
                                token: token.clone(),
                                result,
                            }))
                            .is_err()
                        {
                            break;
                        }
                    }
                    std::thread::sleep(Duration::from_millis(450));
                }
            })?;
        Ok(watch)
    }
}

fn may_replace(prefs: &Preferences, id: &str, last: &serde_json::Value) -> bool {
    prefs.str(bae_prefs::keys::SKIN) == id && prefs.custom_skin(id) == Some(last)
}

impl Shell {
    pub(super) fn accept_skin_file(&mut self, loaded: Loaded) {
        let Some(watch) = &mut self.skin_watch else {
            return;
        };
        if !loaded.token.ptr_eq(&Arc::downgrade(&watch.token)) {
            return;
        }
        let skin = match loaded.result {
            Ok(skin) => *skin,
            Err(error) if watch.last.is_none() => {
                self.skin_watch = None;
                self.skin_error(&error);
                return;
            }
            Err(error) => {
                tracing::warn!("keeping the last valid skin: {error}");
                return;
            }
        };
        let open = self.workspace.preferences_open();
        let current = self.prefs.current();
        let prefs = if open {
            self.workspace.settings_draft()
        } else {
            &current
        };
        let allowed = match &watch.last {
            None => open && prefs.custom_skin(&skin.id).is_none(),
            Some(last) => may_replace(prefs, &skin.id, last),
        };
        if !allowed {
            self.skin_watch = None;
            return;
        }
        let value = skin.to_json();
        watch.last = Some(value.clone());
        if open {
            self.workspace.import_skin(skin);
        } else {
            let mut next = (*current).clone();
            next.set_custom_skin(&skin.id, value);
            if let Err(error) =
                save(self.app.resource::<AppDirs>(), &next).and_then(|()| self.prefs.set(next))
            {
                self.skin_error(&error.to_string());
                return;
            }
            Skin::retain_resources(&self.prefs.current());
            bae_ui::settings::apply(&self.prefs.current());
        }
        self.request_redraw();
    }
}

#[test]
fn an_external_save_cannot_replace_a_different_or_edited_skin() {
    use bae_prefs::keys;
    let before = serde_json::json!({"name":"From file"});
    let mut prefs = Preferences::default();
    prefs.set_custom_skin("custom-1", before.clone());
    assert!(!may_replace(&prefs, "custom-1", &before));
    prefs.set(keys::SKIN, "custom-1");
    assert!(may_replace(&prefs, "custom-1", &before));
    prefs.set_custom_skin("custom-1", serde_json::json!({"name":"Local changes"}));
    assert!(!may_replace(&prefs, "custom-1", &before));
}
