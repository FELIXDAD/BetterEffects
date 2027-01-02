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

/// Read only selected resources. A combined skin may supply both profiles.
pub(super) fn restore(dirs: Option<&AppDirs>, prefs: &Preferences) -> Option<String> {
    use bae_prefs::keys;
    let mut warning = None;
    for field in [keys::SKIN, keys::MOTION_SKIN] {
        let id = prefs.str(field);
        let Some(value) = prefs.custom_skin(id) else {
            continue;
        };
        let Some(key) = Skin::resource_key(value) else {
            continue;
        };
        if !Skin::resources_loaded(key) {
            if let Some(skin) = dirs.and_then(|dirs| load(dirs, id, key)) {
                skin.keep_resources();
            } else {
                warning.get_or_insert_with(|| missing(id, value, field == keys::SKIN));
            }
        }
    }
    warning
}

fn missing(id: &str, value: &serde_json::Value, selected: bool) -> String {
    let name = |field: &str| value.get(field)?.as_str().filter(|s| !s.is_empty());
    let zh = bae_ui::i18n::lang() == bae_ui::i18n::Lang::Zh;
    let title = name(if zh { "name_zh" } else { "name" })
        .or_else(|| name("name"))
        .unwrap_or(id);
    let text = if selected {
        super::tr("Could not load the resources for “{skin}”. Using Classic.")
    } else {
        super::tr("Could not load the resources for “{skin}”.")
    };
    text.replace("{skin}", title)
}

fn load(dirs: &AppDirs, id: &str, key: &str) -> Option<Skin> {
    match Skin::from_path(id, &location(dirs, key)) {
        Ok(skin) if skin.resource_id() == key => return Some(skin),
        Ok(_) => tracing::warn!("resource mismatch for {id}"),
        Err(error) => tracing::warn!("could not restore skin {id}: {error}"),
    }
    None
}

pub(crate) const LOAD_CARDS: &str = "appearance.load_skin_cards";

#[derive(Debug)]
pub(super) struct Card {
    id: String,
    key: String,
    skin: Option<Skin>,
}

impl Shell {
    pub(super) fn load_skin_cards(&mut self, picker: bool) {
        let Some(dirs) = self.app.resource::<AppDirs>().cloned() else {
            return;
        };
        if let Some(requested) = &mut self.loading_skins {
            *requested |= picker;
            return;
        }
        let plugins = picker.then(bae_ui::skin::pending_plugged).flatten();
        let prefs = self.prefs.current();
        let mut pending = std::collections::BTreeMap::new();
        for (id, value) in prefs.custom_skins() {
            if let Some(key) = Skin::resource_key(value)
                && !Skin::resources_loaded(key)
            {
                pending
                    .entry(key.to_owned())
                    .or_insert_with(|| id.to_owned());
            }
        }
        if pending.is_empty() && plugins.is_none() {
            return;
        }
        let proxy = self.proxy.clone();
        match std::thread::Builder::new()
            .name("skin cards".into())
            .spawn(move || {
                if let Some(load) = plugins {
                    load();
                }
                let mut cards = Vec::new();
                for (key, id) in pending {
                    let skin = load(&dirs, &id, &key);
                    cards.push(Card { id, key, skin });
                }
                let _ = proxy.send_event(UserEvent::SkinCards(cards));
            }) {
            Ok(_) => self.loading_skins = Some(false),
            Err(error) => self.skin_error(&error.to_string()),
        }
    }

    pub(super) fn accept_skin_cards(&mut self, cards: Vec<Card>) {
        let picker_pending = self.loading_skins.take().unwrap_or_default();
        let saved = self.prefs.current();
        let mut notice = None;
        for card in cards {
            // A user can delete the skin or replace it while the worker runs.
            if let Some(value) = saved.custom_skin(&card.id)
                && Skin::resource_key(value) == Some(card.key.as_str())
            {
                if let Some(skin) = card.skin {
                    skin.keep_resources();
                } else {
                    notice.get_or_insert_with(|| missing(&card.id, value, false));
                }
            }
        }
        if self.workspace.preferences_open() {
            self.workspace.settings_dialog().refresh_skin_cards();
            if picker_pending {
                self.load_skin_cards(true);
            }
            if let Some(text) = notice {
                self.set_notice(text);
            }
            self.request_redraw();
        }
    }
}

/// Only retire digests from the previous successful snapshot. Never sweep
/// unrelated files, follow a replacement directory link, or remove a shared copy.
pub(crate) fn cleanup(
    dirs: Option<&AppDirs>,
    before: &Preferences,
    saved: &Preferences,
    draft: &Preferences,
) {
    let Some(dirs) = dirs else { return };
    for (_, value) in before.custom_skins() {
        let Some(key) = Skin::resource_key(value) else {
            continue;
        };
        if [saved, draft].iter().any(|prefs| {
            prefs
                .custom_skins()
                .any(|(_, v)| Skin::resource_key(v) == Some(key))
        }) {
            continue;
        }
        let path = location(dirs, key);
        if dirs
            .data
            .join("Skins")
            .symlink_metadata()
            .is_ok_and(|m| m.is_dir())
            && path.symlink_metadata().is_ok_and(|m| m.is_file())
            && let Err(error) = std::fs::remove_file(path)
        {
            tracing::warn!("could not remove an unused skin archive: {error}");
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
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant, SystemTime};

fn poll_delay(open: bool, quiet: Duration) -> Option<Duration> {
    if open {
        Some(Duration::from_millis(450))
    } else {
        (quiet < Duration::from_secs(600)).then(|| Duration::from_secs(2))
    }
}

/// The workspace owns the only strong reference. Discarding an import,
/// opening another file or quitting retires the observer and queued results.
pub(crate) struct Watch {
    token: Arc<AtomicBool>,
    last: Option<(String, serde_json::Value)>,
}

#[derive(Debug)]
pub(super) struct Loaded {
    token: Weak<AtomicBool>,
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
    pub(crate) fn set_open(&self, open: bool) {
        self.token.store(open, Ordering::Relaxed);
    }

    pub(crate) fn retain_selected(watch: &mut Option<Self>, prefs: &Preferences) {
        if let Some(source) = watch
            && !source
                .last
                .as_ref()
                .is_some_and(|(id, last)| may_replace(prefs, id, last))
        {
            *watch = None;
        }
    }

    pub(super) fn start(proxy: Proxy, id: String, path: PathBuf) -> io::Result<Self> {
        let watch = Self {
            token: Arc::new(AtomicBool::new(true)),
            last: None,
        };
        let token = Arc::downgrade(&watch.token);
        std::thread::Builder::new()
            .name("skin source".into())
            .spawn(move || {
                let mut paths = vec![path.clone()];
                let mut seen = Vec::new();
                let mut last_change = Instant::now();
                while let Some(open) = token.upgrade().map(|t| t.load(Ordering::Relaxed)) {
                    if open {
                        last_change = Instant::now();
                    }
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
                        last_change = Instant::now();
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
                    let Some(delay) = poll_delay(open, last_change.elapsed()) else {
                        break;
                    };
                    std::thread::sleep(delay);
                }
            })?;
        Ok(watch)
    }
}

fn may_replace(prefs: &Preferences, id: &str, last: &serde_json::Value) -> bool {
    (prefs.str(bae_prefs::keys::SKIN) == id || prefs.str(bae_prefs::keys::MOTION_SKIN) == id)
        && prefs.custom_skin(id) == Some(last)
}

impl Shell {
    pub(super) fn accept_skin_file(&mut self, loaded: Loaded) {
        let Some(watch) = &self.workspace.skin_watch else {
            return;
        };
        if !loaded.token.ptr_eq(&Arc::downgrade(&watch.token)) {
            return;
        }
        let skin = match loaded.result {
            Ok(skin) => *skin,
            Err(error) if watch.last.is_none() => {
                self.workspace.skin_watch = None;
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
            Some((id, last)) => id == &skin.id && may_replace(prefs, id, last),
        };
        if !allowed {
            self.workspace.skin_watch = None;
            return;
        }
        let id = skin.id.clone();
        let value = skin.to_json();
        if open {
            self.workspace.import_skin(skin);
            Skin::retain_referenced(&[&current, self.workspace.settings_draft()]);
        } else {
            let mut next = (*current).clone();
            next.set_custom_skin(&skin.id, value.clone());
            if let Err(error) =
                save(self.app.resource::<AppDirs>(), &next).and_then(|()| self.prefs.set(next))
            {
                self.skin_error(&error.to_string());
                return;
            }
            let saved = self.prefs.current();
            cleanup(self.app.resource::<AppDirs>(), &current, &saved, &saved);
            Skin::retain_resources(&saved);
            self.workspace.settings_dialog().apply_saved(&saved);
        }
        if let Some(watch) = &mut self.workspace.skin_watch {
            watch.last = Some((id, value));
        }
        self.request_redraw();
    }
}

#[test]
fn startup_checks_only_the_selected_package_and_names_a_missing_skin() {
    let dir = tempfile::tempdir().unwrap();
    let dirs = AppDirs::under_root(dir.path());
    let mut prefs = Preferences::default();
    let key = "af".repeat(32);
    prefs.set_custom_skin(
        "custom-1",
        serde_json::json!({"name":"Harbor","_skin_assets": key}),
    );
    assert!(restore(Some(&dirs), &prefs).is_none());
    prefs.set(bae_prefs::keys::SKIN, "custom-1");
    assert!(restore(Some(&dirs), &prefs).unwrap().contains("Harbor"));
}

#[test]
fn cleanup_only_reclaims_previously_owned_unreferenced_archives() {
    let dir = tempfile::tempdir().unwrap();
    let dirs = AppDirs::under_root(dir.path());
    let mut before = Preferences::default();
    let key = "ad".repeat(32);
    let path = location(&dirs, &key);
    let other = location(&dirs, &"be".repeat(32));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "owned").unwrap();
    std::fs::write(&other, "unrelated").unwrap();
    let value = serde_json::json!({"_skin_assets":key});
    before.set_custom_skin("custom-1", value.clone());
    let mut shared = Preferences::default();
    shared.set_custom_skin("custom-2", value);
    let empty = Preferences::default();
    cleanup(Some(&dirs), &before, &shared, &empty);
    assert!(path.exists());
    cleanup(Some(&dirs), &before, &empty, &shared);
    assert!(path.exists());
    cleanup(Some(&dirs), &before, &empty, &empty);
    assert!(!path.exists());
    assert!(other.exists());
}

#[test]
fn watcher_retires_after_ten_quiet_minutes_outside_preferences() {
    let two = Some(Duration::from_secs(2));
    assert_eq!(poll_delay(false, Duration::from_secs(599)), two);
    assert_eq!(poll_delay(false, Duration::from_secs(600)), None);
    assert_eq!(
        poll_delay(true, Duration::from_secs(600)),
        Some(Duration::from_millis(450))
    );
}

#[test]
fn closing_preferences_stops_unselected_and_pending_sources() {
    let mut prefs = Preferences::default();
    let value = serde_json::json!({"name":"From file"});
    let mut watch = Some(Watch {
        token: Arc::new(AtomicBool::new(true)),
        last: Some(("custom-1".into(), value.clone())),
    });
    let worker = Arc::downgrade(&watch.as_ref().unwrap().token);
    prefs.set(bae_prefs::keys::SKIN, "custom-1");
    prefs.set_custom_skin("custom-1", value);
    Watch::retain_selected(&mut watch, &prefs);
    assert!(worker.upgrade().is_some());
    Watch::retain_selected(&mut watch, &Preferences::default());
    assert!(worker.upgrade().is_none());
    let mut pending = Some(Watch {
        token: Arc::new(AtomicBool::new(true)),
        last: None,
    });
    Watch::retain_selected(&mut pending, &prefs);
    assert!(pending.is_none());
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
