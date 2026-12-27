//! What plug-ins keep in AE's preferences (the AEGP Persistent Data suite), by section and
//! key. As in AE (26.2.1) everything is kept as text: a number asked for as text is its
//! digits, a text asked for as a number is the number it begins with, 0 without one.
//!
//! It is there again after BAE was ended: in the file BAE names
//! ([`bae_aex_host::ipc::PREFERENCES_ENV`]), which every plug-in's process reads and writes.
//! Without one it is there while this process runs.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use serde_json::{Map, Value};

/// Section and key.
pub(super) type Key = (Vec<u8>, Vec<u8>);

#[derive(Default)]
struct Kept {
    values: BTreeMap<Key, Vec<u8>>,
    /// When the file was as `values` are, and how long it was.
    read: Option<(SystemTime, u64)>,
}

static KEPT: Mutex<Kept> = Mutex::new(Kept {
    values: BTreeMap::new(),
    read: None,
});

static FILE: LazyLock<Option<PathBuf>> =
    LazyLock::new(|| std::env::var_os(bae_aex_host::ipc::PREFERENCES_ENV).map(PathBuf::from));

/// Bytes as text and back: each is the character of its number.
fn text(bytes: &[u8]) -> String {
    bytes.iter().map(|b| char::from(*b)).collect()
}

fn bytes(text: &str) -> Vec<u8> {
    text.chars()
        .map(|c| u8::try_from(c).unwrap_or(b'?'))
        .collect()
}

fn parse(file: &str) -> Option<BTreeMap<Key, Vec<u8>>> {
    let sections: Map<String, Value> = serde_json::from_str(file).ok()?;
    let mut values = BTreeMap::new();
    for (section, keys) in &sections {
        for (key, value) in keys.as_object()? {
            values.insert((bytes(section), bytes(key)), bytes(value.as_str()?));
        }
    }
    Some(values)
}

fn written(values: &BTreeMap<Key, Vec<u8>>) -> String {
    let mut sections = Map::new();
    for ((section, key), value) in values {
        let section = sections
            .entry(text(section))
            .or_insert_with(|| Map::new().into());
        if let Some(keys) = section.as_object_mut() {
            keys.insert(text(key), text(value).into());
        }
    }
    Value::Object(sections).to_string()
}

impl Kept {
    /// Reads `file` when it is another than the last one read.
    fn look(&mut self, file: &Path) {
        let now = std::fs::metadata(file).ok();
        let now = now.and_then(|m| Some((m.modified().ok()?, m.len())));
        if now.is_none() || now == self.read {
            return;
        }
        match std::fs::read_to_string(file)
            .ok()
            .as_deref()
            .and_then(parse)
        {
            Some(values) => {
                self.values = values;
                self.read = now;
            }
            None => eprintln!("bae-aex-runner: the preferences of plug-ins could not be read"),
        }
    }

    fn save(&mut self, file: &Path) -> std::io::Result<()> {
        // (The other processes see the old one or the new one, never half of it.)
        let new = file.with_extension(format!("{}.new", std::process::id()));
        std::fs::write(&new, written(&self.values))?;
        std::fs::rename(&new, file)?;
        let is = std::fs::metadata(file)?;
        self.read = Some((is.modified()?, is.len()));
        Ok(())
    }
}

/// What is kept now.
fn kept() -> MutexGuard<'static, Kept> {
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(file) = &*FILE {
        kept.look(file);
    }
    kept
}

/// Changes what is kept, one process at a time.
fn change(with: impl FnOnce(&mut BTreeMap<Key, Vec<u8>>)) {
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(file) = &*FILE else {
        return with(&mut kept.values);
    };
    if let Some(folder) = file.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    let lock = std::fs::File::create(file.with_extension("lock"));
    if let Ok(lock) = &lock {
        let _ = lock.lock();
    }
    kept.look(file);
    with(&mut kept.values);
    if let Err(e) = kept.save(file) {
        eprintln!("bae-aex-runner: the preferences of plug-ins were not saved: {e}");
    }
    // (The lock goes with its file.)
}

pub(super) fn get(key: &Key) -> Option<Vec<u8>> {
    kept().values.get(key).cloned()
}

pub(super) fn set(key: Key, value: Vec<u8>) {
    if get(&key).as_ref() != Some(&value) {
        change(|values| {
            values.insert(key, value);
        });
    }
}

pub(super) fn remove(key: &Key) {
    if get(key).is_some() {
        change(|values| {
            values.remove(key);
        });
    }
}

/// The keys of `section`.
pub(super) fn keys(section: &[u8]) -> Vec<Vec<u8>> {
    let kept = kept();
    let own = kept.values.keys().filter(|(s, _)| s == section);
    own.map(|(_, key)| key.clone()).collect()
}

/// The sections that have a key, each once.
pub(super) fn sections() -> Vec<Vec<u8>> {
    let mut all: Vec<Vec<u8>> = kept().values.keys().map(|(s, _)| s.clone()).collect();
    all.dedup();
    all
}

/// Where plug-ins may keep files of their own.
pub(super) fn folder() -> Option<PathBuf> {
    let folder = FILE.as_ref()?.parent()?.to_owned();
    std::fs::create_dir_all(&folder).ok()?;
    Some(folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every byte comes back, and what another process wrote is seen.
    #[test]
    fn a_file_has_what_was_kept() {
        let mut values = BTreeMap::new();
        let all: Vec<u8> = (0..=255).collect();
        values.insert((b"Glow".to_vec(), b"Data".to_vec()), all);
        values.insert((b"Glow".to_vec(), b"Size".to_vec()), b"12".to_vec());
        values.insert((vec![0xb2, 0xe2], b"".to_vec()), Vec::new());
        assert_eq!(parse(&written(&values)).unwrap(), values);

        let folder = std::env::temp_dir().join(format!("bae-prefs-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("plug-in settings.json");
        let mut one = Kept { values, read: None };
        one.save(&file).unwrap();
        let mut other = Kept::default();
        other.look(&file);
        assert_eq!(other.values, one.values);
        assert_eq!(other.read, one.read);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
