//! The pictures of the Project panel's icon view on the disk: the next time the project is open
//! they are there at once. What was not looked at for the longest time makes room.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use bae_media::small::Small;

/// What they take at most, and what is left once some made room.
const MOST: u64 = 256 << 20;
const AFTER: u64 = 192 << 20;
/// How many are written before what they take is looked at again.
const OFTEN: usize = 500;

pub(crate) struct Store {
    folder: PathBuf,
    most: u64,
    after: u64,
    written: std::sync::atomic::AtomicUsize,
}

impl Store {
    /// In the folder `cache` of what can be made anew. `None`: nothing can be written there.
    pub(super) fn in_cache(cache: &Path) -> Option<Self> {
        let folder = cache.join("thumbnails");
        std::fs::create_dir_all(&folder).ok()?;
        let store = Self {
            folder,
            most: MOST,
            after: AFTER,
            written: Default::default(),
        };
        store.make_room();
        Some(store)
    }

    fn path(&self, key: u64) -> PathBuf {
        self.folder.join(format!("{key:016x}"))
    }

    pub(super) fn get(&self, key: u64) -> Option<Small> {
        let path = self.path(key);
        let small = Small::read(&path)?;
        // (It was looked at now.)
        if let Ok(file) = std::fs::File::options().append(true).open(&path) {
            let _ = file.set_modified(SystemTime::now());
        }
        Some(small)
    }

    pub(super) fn put(&self, key: u64, small: &Small) {
        if let Err(error) = small.write(&self.path(key)) {
            tracing::debug!("a picture was not written: {error}");
        }
        let written = &self.written;
        if written.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % OFTEN == OFTEN - 1 {
            self.make_room();
        }
    }

    fn make_room(&self) {
        let entries = std::fs::read_dir(&self.folder).into_iter().flatten();
        let mut files: Vec<(SystemTime, u64, PathBuf)> = (entries.flatten())
            .filter_map(|e| {
                let meta = e.metadata().ok().filter(std::fs::Metadata::is_file)?;
                let at = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                Some((at, meta.len(), e.path()))
            })
            .collect();
        let mut all: u64 = files.iter().map(|(_, size, _)| size).sum();
        if all <= self.most {
            return;
        }
        files.sort_unstable();
        for (_, size, path) in files {
            if all <= self.after {
                break;
            }
            if std::fs::remove_file(path).is_ok() {
                all -= size;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_not_looked_at_for_the_longest_time_makes_room() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::in_cache(dir.path()).unwrap();
        // (Half transparent: they are kept as they are.)
        let small = |n: u8| Small {
            size: [16, 9],
            rgba: (0..16 * 9).flat_map(|i| [n, i as u8, 7, 128]).collect(),
        };
        assert_eq!(store.get(1), None);
        for key in 1..=6 {
            store.put(key, &small(key as u8));
            let old = SystemTime::now() - std::time::Duration::from_secs(1000 - key);
            let path = store.path(key);
            let file = std::fs::File::options().append(true).open(path);
            file.unwrap().set_modified(old).unwrap();
        }
        assert_eq!(store.get(1), Some(small(1)));
        let one = std::fs::metadata(store.path(1)).unwrap().len();
        (store.most, store.after) = (one * 5, one * 3 + one / 2);
        store.make_room();
        let left: Vec<u64> = (1..=6).filter(|key| store.get(*key).is_some()).collect();
        assert_eq!(left, [1, 5, 6]);
    }

    #[test]
    fn icon_cache_respects_the_limit_even_after_one_write() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::in_cache(dir.path()).unwrap();
        (store.most, store.after) = (10, 0);
        let other = store.folder.join("unrelated");
        std::fs::write(&other, b"other").unwrap();
        store.put(
            5,
            &Small {
                size: [10, 10],
                rgba: vec![20; 400],
            },
        );
        assert!(!store.path(5).exists());
        assert_eq!(std::fs::read(other).unwrap(), b"other");
    }
}
