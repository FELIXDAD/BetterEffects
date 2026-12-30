//! The small part of each Windows plug-in needed to find its effects. The runner
//! still reads the plug-in itself. Never take a library path from the cache.

use super::{Found, scan_with};
use crate::binary::{Order, PluginFile, read_collecting, read_pipl, read_plugin};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const FORMAT: u32 = 1;
const MAX_BYTES: usize = 16 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct Index {
    format: u32,
    files: BTreeMap<PathBuf, Entry>,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    stamp: (u64, u64),
    by_adobe: bool,
    pipls: Vec<Vec<u8>>,
}

impl Entry {
    fn plugin(&self, path: &Path) -> Option<PluginFile> {
        let mut effects = Vec::new();
        for pipl in &self.pipls {
            effects.push(read_pipl(pipl, Order::Little).ok()?);
        }
        Some(PluginFile {
            library: path.to_owned(),
            effects,
            by_adobe: self.by_adobe,
        })
    }
}

fn stamp(path: &Path) -> Option<(u64, u64)> {
    let file = path.metadata().ok()?;
    let time = file.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    file.is_file()
        .then_some((file.len(), time.as_nanos() as u64))
}

fn load(path: &Path) -> Option<Index> {
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path).ok()?;
    file.take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > MAX_BYTES {
        return None;
    }
    bae_model::read_json::<Index>(&bytes)
        .ok()
        .filter(|i| i.format == FORMAT)
}

/// As [`super::scan`], reusing only the PiPLs and maker of unchanged files.
/// An explicit search (`refresh`) reads every DLL and replaces the index.
pub fn scan_cached(folders: &[PathBuf], path: &Path, refresh: bool) -> Found {
    let mut old = if refresh { None } else { load(path) }
        .map(|i| i.files)
        .unwrap_or_default();
    let mut files = BTreeMap::new();
    let mut hits = 0;
    let mut changed = refresh;
    // A byte in a JSON array takes up to four bytes. Limit what we copy even
    // from a DLL whose resource table names the same large slice repeatedly.
    let mut left = MAX_BYTES / 4;
    let found = scan_with(folders, |file| {
        let Some(before) = stamp(file) else {
            return read_plugin(file);
        };
        if let Some(entry) = old.remove(file) {
            if entry.stamp == before
                && let Some(plugin) = entry.plugin(file)
            {
                files.insert(file.to_owned(), entry);
                hits += 1;
                return Ok(plugin);
            }
            changed = true;
        }
        let mut pipls = Vec::new();
        let mut size = 0usize;
        let plugin = read_collecting(file, &mut |pipl| {
            size = size.saturating_add(pipl.len());
            if size <= left {
                pipls.push(pipl.to_vec());
            }
        })?;
        if size <= left && stamp(file) == Some(before) && file.to_str().is_some() {
            left -= size;
            files.insert(
                file.to_owned(),
                Entry {
                    stamp: before,
                    by_adobe: plugin.by_adobe,
                    pipls,
                },
            );
            changed = true;
        }
        Ok(plugin)
    });
    tracing::debug!(hits, files = files.len(), "AE plug-in PiPL cache");
    if (changed || !old.is_empty())
        && let Ok(bytes) = serde_json::to_vec(&Index {
            format: FORMAT,
            files,
        })
        && bytes.len() <= MAX_BYTES
        && let Err(error) = bae_platform::settings::write_atomic(path, &bytes)
    {
        tracing::debug!("Could not save AE plug-in PiPLs: {error}");
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{dll, effect_aex, effect_pipl_windows};
    use std::fs;

    #[test]
    fn unchanged_files_are_reused_until_an_explicit_search() {
        let dir = tempfile::tempdir().unwrap();
        let folders = [dir.path().to_owned()];
        let path = dir.path().join("effect.aex");
        let cache = dir.path().join("index.json");
        let name = |refresh| {
            let found = scan_cached(&folders, &cache, refresh);
            found.effects[0].descriptor.name.clone()
        };
        effect_aex(&path, "Vendor Glow", "Old", 1, &[]);
        assert_eq!(name(false), "Old");
        let original = path.metadata().unwrap().modified().unwrap();
        effect_aex(&path, "Vendor Glow", "New", 1, &[]);
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(original)
            .unwrap();
        assert_eq!(name(false), "Old");
        assert_eq!(name(true), "New");
        assert_eq!(name(false), "New");
    }

    #[test]
    fn a_newer_copy_wins_and_removing_it_restores_the_old_one() {
        let dir = tempfile::tempdir().unwrap();
        let folders = [dir.path().to_owned()];
        let first = dir.path().join("first.aex");
        let second = dir.path().join("second.aex");
        let cache = dir.path().join("index.json");
        let scan = || scan_cached(&folders, &cache, false);
        effect_aex(&first, "Vendor Glow", "Glow", 1, &[]);
        assert_eq!(scan().effects[0].path, first);
        effect_aex(&second, "Vendor Glow", "Glow", 2, &[]);
        assert_eq!(scan().effects[0].path, second);
        fs::remove_file(&second).unwrap();
        let pipl = |name| ("PiPL", effect_pipl_windows(name, name, 3));
        fs::write(&first, dll(&[pipl("Vendor Ray"), pipl("Vendor Glow")])).unwrap();
        let found = scan();
        assert_eq!(found.effects.len(), 2);
        assert_eq!(found.effects[0].effect, 1);
        assert_eq!(found.effects[1].effect, 0);
        assert_eq!(load(&cache).unwrap().files.len(), 1);
        let hit = scan();
        assert_eq!(hit.effects[0].effect, 1);
        assert_eq!(hit.effects[1].effect, 0);
    }

    #[test]
    fn damaged_or_unwritable_cache_does_not_hide_effects() {
        let dir = tempfile::tempdir().unwrap();
        let folders = [dir.path().to_owned()];
        let file = dir.path().join("glow.aex");
        let cache = dir.path().join("index.json");
        effect_aex(&file, "Vendor Glow", "Glow", 1, &[]);
        let scan = || scan_cached(&folders, &cache, false);
        fs::write(&cache, b"{").unwrap();
        assert_eq!(scan().effects.len(), 1);
        let mut index = load(&cache).unwrap();
        index.files.get_mut(&file).unwrap().pipls[0].clear();
        fs::write(&cache, serde_json::to_vec(&index).unwrap()).unwrap();
        assert_eq!(scan().effects.len(), 1);
        assert!(load(&cache).unwrap().files[&file].plugin(&file).is_some());
        fs::remove_file(&cache).unwrap();
        fs::create_dir(&cache).unwrap();
        assert_eq!(scan().effects.len(), 1);
    }
}
