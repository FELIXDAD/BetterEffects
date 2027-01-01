//! Startup choices are keyed by file, independently of the disposable description cache.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use bae_model::ColdCollect as _;
use bae_platform::{SettingsFile, VersionedSettings};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::catalog::{Unused, stamp};

pub const DISABLED: &str = "You disabled this plug-in. Enable it in Preferences > Plug-in & Script Folders > Plug-in Startup.";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Failure {
    pub path: PathBuf,
    stamp: (u64, u64),
    pub why: String,
    #[serde(default)]
    effects: Vec<String>,
    pub enabled: bool,
    pub asked: bool,
}

impl Failure {
    pub fn effects(&self) -> &[String] {
        &self.effects
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Choices(Vec<Failure>);

impl VersionedSettings for Choices {
    const KIND: &'static str = "bae-plug-in-startup";
    const VERSION: u32 = 1;
}

#[derive(Default)]
struct List {
    saved: BTreeMap<PathBuf, Failure>,
    skipped: std::collections::BTreeSet<String>,
    rows: BTreeMap<PathBuf, Failure>,
}

/// Shared by background discovery and the window. The UI never waits for a search.
pub struct Startup {
    file: SettingsFile<Choices>,
    list: Mutex<List>,
    writes: Mutex<()>,
    pending: AtomicUsize,
    retry: Mutex<Vec<PathBuf>>,
    // Append-only for the session, independent of rescans and saved settings.
    times: Mutex<Vec<(PathBuf, Duration)>>,
}

impl Startup {
    pub(crate) fn new(file: PathBuf) -> Self {
        Self {
            file: SettingsFile::new(file),
            list: Mutex::default(),
            writes: Mutex::default(),
            pending: AtomicUsize::new(0),
            retry: Mutex::default(),
            times: Mutex::default(),
        }
    }

    pub fn for_app(dirs: &bae_platform::AppDirs) -> Self {
        Self::new(dirs.config_file("plug-in-startup.json"))
    }

    /// Used as a tracing field expression. When the event is filtered out,
    /// neither the elapsed clock read nor this copy takes place.
    pub(crate) fn logged(source: Option<&Self>, path: &Path, elapsed: Duration) -> Duration {
        if let Some(source) = source {
            source.times.lock().push((path.to_owned(), elapsed));
        }
        elapsed
    }

    /// The open Preferences page copies only new records. A file can have
    /// both an effect description and a general plug-in entry point.
    pub fn copy_times(&self, from: usize, totals: &mut HashMap<PathBuf, Duration>) -> usize {
        let times = self.times.lock();
        for (path, elapsed) in &times[from.min(times.len())..] {
            *totals.entry(path.clone()).or_default() += *elapsed;
        }
        times.len()
    }

    pub(crate) fn begin(&self) {
        let _turn = self.writes.lock();
        let saved = self
            .file
            .load()
            .value
            .0
            .into_iter()
            .map(|f| (f.path.clone(), f))
            .cold_map();
        *self.list.lock() = List {
            saved,
            ..List::default()
        };
        self.pending.store(0, Ordering::Release);
    }

    /// Check before selecting between same-name effects and before starting any runner.
    pub(crate) fn enabled(&self, path: &Path) -> bool {
        let Some(old) = self.list.lock().saved.get(path).cloned() else {
            return true;
        };
        // A failed revision gets a fresh chance after an update. A deliberate
        // opt-out of a working file remains in force until the user undoes it.
        if old.enabled || (!old.why.is_empty() && old.stamp != stamp(path)) {
            return true;
        }
        let mut list = self.list.lock();
        list.skipped.extend(old.effects.iter().cloned());
        list.rows.insert(path.to_owned(), old);
        false
    }

    pub(crate) fn failed(&self, path: &Path, why: &str, effects: &[String]) {
        let failure = Failure {
            path: path.to_owned(),
            stamp: stamp(path),
            why: why.to_owned(),
            effects: effects.to_vec(),
            enabled: true,
            asked: crate::windows::asked(path),
        };
        self.list.lock().rows.insert(path.to_owned(), failure);
    }

    pub(crate) fn finish(&self) {
        let list = self.list.lock();
        let new: Vec<_> = list
            .rows
            .values()
            .filter(|row| row.enabled)
            .filter(|row| {
                list.saved
                    .get(&row.path)
                    .is_none_or(|old| old.stamp != row.stamp)
            })
            .cloned()
            .collect();
        drop(list);
        // Remember the notice even when the user never opens the list.
        if !new.is_empty()
            && let Err(e) = self.persist(&new, false)
        {
            tracing::warn!("Could not remember plug-in failures: {e}");
        }
        self.pending.store(new.len(), Ordering::Release);
        bae_gpu::warm_up::request_redraw();
    }

    pub fn take_new_count(&self) -> usize {
        self.pending.swap(0, Ordering::AcqRel)
    }

    pub fn rows(&self) -> Vec<Failure> {
        let mut rows: Vec<_> = self.list.lock().rows.values().cloned().collect();
        rows.sort_by_cached_key(|f| (!f.asked, f.path.file_name().map(|s| s.to_ascii_lowercase())));
        rows
    }

    pub fn disabled(&self) -> Vec<Unused> {
        self.list
            .lock()
            .rows
            .values()
            .filter(|row| !row.enabled)
            .map(|row| Unused {
                path: row.path.clone(),
                why: DISABLED.into(),
                effects: row.effects.clone(),
            })
            .collect()
    }

    pub(crate) fn take_retries(&self) -> Vec<PathBuf> {
        std::mem::take(&mut *self.retry.lock())
    }

    /// Called only by the Preferences worker. Include working files without
    /// writing a settings entry or creating a startup notice for each one.
    pub fn choices(&self, files: BTreeMap<PathBuf, Vec<String>>) -> Vec<Failure> {
        let mut rows: BTreeMap<_, _> = self
            .file
            .load()
            .value
            .0
            .into_iter()
            .filter(|f| !f.enabled && (f.why.is_empty() || f.stamp == stamp(&f.path)))
            .map(|f| (f.path.clone(), f))
            .collect();
        for f in self.rows() {
            rows.insert(f.path.clone(), f);
        }
        for (path, names) in files {
            let item = rows.entry(path.clone()).or_insert_with(|| Failure {
                stamp: stamp(&path),
                path,
                enabled: true,
                why: String::new(),
                asked: false,
                effects: Vec::new(),
            });
            item.effects.extend(names);
            item.effects.sort_unstable();
            item.effects.dedup();
        }
        rows.into_values().collect()
    }

    /// Only consulted for effects with no active definition.
    pub fn disabled_effect(&self, name: &str) -> bool {
        self.list.lock().skipped.contains(name)
    }

    pub fn save(&self, rows: &[Failure]) -> std::io::Result<bool> {
        self.persist(rows, true)
    }

    fn persist(&self, rows: &[Failure], user: bool) -> std::io::Result<bool> {
        let _turn = self.writes.lock();
        // In safe mode the scanner never ran. Preserve choices for unseen files.
        let mut saved: BTreeMap<_, _> = self
            .file
            .load()
            .value
            .0
            .into_iter()
            .map(|f| (f.path.clone(), f))
            .collect();
        let mut changed = false;
        let mut unseen = false;
        let mut retry = Vec::new();
        for row in rows {
            if user && row.why.is_empty() && row.enabled {
                changed |= saved.remove(&row.path).is_some();
                continue;
            }
            if let Some(old) = saved.get(&row.path)
                && old.stamp == row.stamp
            {
                if !user || old.enabled == row.enabled {
                    continue;
                }
                changed = true;
                if row.enabled {
                    retry.push(row.path.clone());
                }
            } else {
                unseen = true;
                changed |= !row.enabled;
            }
            saved.insert(row.path.clone(), row.clone());
        }
        if !changed && !unseen {
            return Ok(false);
        }
        self.file
            .save(&Choices(saved.values().cloned().collect()))?;
        self.retry.lock().extend(retry);
        let mut list = self.list.lock();
        list.saved = saved;
        for row in rows {
            if user && row.why.is_empty() {
                if row.enabled {
                    list.rows.remove(&row.path);
                } else {
                    list.rows.insert(row.path.clone(), row.clone());
                }
            } else if user
                && let Some(item) = list.rows.get_mut(&row.path)
                && item.stamp == row.stamp
            {
                item.enabled = row.enabled;
            }
        }
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_choices_working_file_keeps_all_names_and_has_no_failure_notice() {
        let dir = tempfile::tempdir().unwrap();
        let make = || Startup::new(dir.path().join("choices.json"));
        let path = dir.path().join("Effects.aex");
        let copy = dir.path().join("other/Effects.aex");
        std::fs::write(&path, "working").unwrap();
        let first = make();
        first.begin();
        let files = [(path.clone(), vec!["One".into(), "Two".into()])];
        let mut rows = first.choices(BTreeMap::from(files));
        rows[0].enabled = false;
        assert!(first.save(&rows).unwrap());
        std::fs::write(&path, "updated").unwrap();
        let next = make();
        next.begin();
        assert!(!next.enabled(&path));
        assert!(next.enabled(&copy));
        assert!(next.disabled_effect("One") && next.disabled_effect("Two"));
        next.finish();
        assert_eq!(next.take_new_count(), 0);
        let mut rows = next.choices(BTreeMap::new());
        assert_eq!(rows.len(), 1);
        rows[0].enabled = true;
        assert!(next.save(&rows).unwrap());
        next.begin();
        assert!(next.enabled(&path));
        assert!(!next.disabled_effect("One"));
    }

    #[test]
    fn startup_times_only_include_logged_phases_and_survive_rescans() {
        let dir = tempfile::tempdir().unwrap();
        let startup = Startup::new(dir.path().join("settings.json"));
        let a = Path::new("one/Plugin");
        let b = Path::new("two/Plugin");
        let ms = Duration::from_millis;
        assert_eq!(Startup::logged(Some(&startup), a, ms(2)), ms(2));
        let mut totals = HashMap::new();
        let next = startup.copy_times(0, &mut totals);
        assert_eq!(next, 1);
        startup.begin();
        Startup::logged(None, a, ms(999));
        Startup::logged(Some(&startup), a, ms(7));
        Startup::logged(Some(&startup), b, ms(11));
        let end = startup.copy_times(next, &mut totals);
        assert_eq!(startup.copy_times(end, &mut totals), 3);
        assert_eq!(totals[a], ms(9));
        assert_eq!(totals[b], ms(11));
    }

    #[test]
    fn notice_once_even_if_the_list_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Glow.aex");
        std::fs::write(&path, "first").unwrap();
        let start = || {
            let startup = Startup::new(dir.path().join("settings.json"));
            startup.begin();
            assert!(startup.enabled(&path));
            startup.failed(&path, "missing", &[]);
            startup.finish();
            startup.take_new_count()
        };
        assert_eq!([start(), start(), start()], [1, 0, 0]);
        std::fs::write(&path, "replacement").unwrap();
        assert_eq!([start(), start()], [1, 0]);
    }

    #[test]
    fn disabled_files_stay_off_until_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let make = || Startup::new(dir.path().join("choices.json"));
        let [a, b, c] = ["A/Glow.aex", "B/Glow.aex", "Blur.aex"].map(|name| dir.path().join(name));
        let first = make();
        first.begin();
        for path in [&a, &b, &c] {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"old").unwrap();
            assert!(first.enabled(path));
            first.failed(path, "missing library", &["BAE Glow".into()]);
            assert_eq!(first.take_new_count(), 0);
        }
        first.finish();
        assert_eq!(first.take_new_count(), 3);
        assert_eq!(first.take_new_count(), 0);
        let mut rows = first.rows();
        for f in &mut rows {
            f.enabled = f.path == b;
            f.asked = f.path == a;
        }
        assert!(first.save(&rows).unwrap());
        assert!(!first.save(&rows).unwrap());
        let next = make();
        next.begin();
        assert!(!next.enabled(&a));
        assert!(next.enabled(&b));
        assert!(!next.enabled(&c));
        next.failed(&b, "still missing", &[]);
        next.finish();
        assert_eq!(next.take_new_count(), 0);
        assert_eq!(next.rows()[0].path, a);
        assert!(
            next.disabled()
                .iter()
                .any(|f| f.path == a && f.why == DISABLED && f.effects == ["BAE Glow"])
        );
        std::fs::write(&a, b"updated").unwrap();
        next.begin();
        assert!(next.enabled(&a));
        next.failed(&a, "other error", &[]);
        assert!(!next.enabled(&c));
        next.finish();
        assert_eq!(next.take_new_count(), 1);
        let mut rows = next.rows();
        for row in &mut rows {
            row.enabled = true;
        }
        assert!(next.save(&rows).unwrap());
        assert_eq!(next.take_retries(), std::slice::from_ref(&c));
        next.begin();
        assert!(next.enabled(&c));
    }
}
