//! Startup failures belong to files, not effect names or the disposable description cache.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use bae_platform::{SettingsFile, VersionedSettings};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::catalog::stamp;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Failure {
    pub path: PathBuf,
    stamp: (u64, u64),
    pub why: String,
    pub enabled: bool,
    pub asked: bool,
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
    rows: BTreeMap<PathBuf, Failure>,
}

/// Shared by background discovery and the window. The UI never waits for a search.
pub struct Startup {
    file: SettingsFile<Choices>,
    list: Mutex<List>,
    pending: AtomicUsize,
}

impl Startup {
    pub(crate) fn new(file: PathBuf) -> Self {
        Self {
            file: SettingsFile::new(file),
            list: Mutex::default(),
            pending: AtomicUsize::new(0),
        }
    }

    pub(crate) fn begin(&self) {
        let saved = self
            .file
            .load()
            .value
            .0
            .into_iter()
            .map(|f| (f.path.clone(), f))
            .collect();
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
        if old.enabled || old.stamp != stamp(path) {
            return true;
        }
        self.list.lock().rows.insert(path.to_owned(), old);
        false
    }

    pub(crate) fn failed(&self, path: &Path, why: &str) {
        let failure = Failure {
            path: path.to_owned(),
            stamp: stamp(path),
            why: why.to_owned(),
            enabled: true,
            asked: crate::windows::asked(path),
        };
        self.list.lock().rows.insert(path.to_owned(), failure);
    }

    pub(crate) fn finish(&self) {
        let list = self.list.lock();
        let new = list
            .rows
            .values()
            .filter(|row| {
                list.saved
                    .get(&row.path)
                    .is_none_or(|old| old.stamp != row.stamp)
            })
            .count();
        self.pending.store(new, Ordering::Release);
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

    /// Save only the revisions the user saw. A replacement during the dialog gets a fresh try.
    pub fn save(&self, rows: &[Failure]) -> std::io::Result<()> {
        let mut saved = self.list.lock().saved.clone();
        saved.extend(rows.iter().map(|f| (f.path.clone(), f.clone())));
        self.file
            .save(&Choices(saved.values().cloned().collect()))?;
        let mut list = self.list.lock();
        list.saved = saved;
        for row in rows {
            if let Some(item) = list.rows.get_mut(&row.path)
                && item.stamp == row.stamp
            {
                item.enabled = row.enabled;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notice_once_even_if_the_list_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Glow.aex");
        std::fs::write(&path, "first").unwrap();
        let start = || {
            let startup = Startup::new(dir.path().join("settings.json"));
            startup.begin();
            assert!(startup.enabled(&path));
            startup.failed(&path, "missing");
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
            first.failed(path, "missing library");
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
        first.save(&rows).unwrap();
        let next = make();
        next.begin();
        assert!(!next.enabled(&a));
        assert!(next.enabled(&b));
        assert!(!next.enabled(&c));
        next.failed(&b, "still missing");
        next.finish();
        assert_eq!(next.take_new_count(), 0);
        assert_eq!(next.rows()[0].path, a);
        std::fs::write(&a, b"updated").unwrap();
        next.begin();
        assert!(next.enabled(&a));
        next.failed(&a, "other error");
        assert!(!next.enabled(&c));
        next.finish();
        assert_eq!(next.take_new_count(), 1);
        let mut rows = next.rows();
        for row in &mut rows {
            row.enabled = true;
        }
        next.save(&rows).unwrap();
        next.begin();
        assert!(next.enabled(&c));
    }
}
