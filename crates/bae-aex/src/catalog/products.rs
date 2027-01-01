//! Collect the product list from the normal discovery pass. Reading PiPLs
//! during an update check is safe here. Describing a file runs its code and
//! belongs to the normal scanner after the user applies the update.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bae_aex_host::scan::{Found, Installed, scan_if};
use bae_platform::discovered::{Discoveries, NATIVE, Product};
use parking_lot::Mutex;

use super::{Known, category, is_needed, registry_id, stamp};

#[derive(Clone, Default)]
pub(crate) struct Index {
    list: Option<Discoveries>,
    own: Vec<PathBuf>,
    files: Arc<Mutex<Files>>,
}

#[derive(Default)]
struct Files {
    rows: BTreeMap<String, Product>,
    folders: Vec<PathBuf>,
    stamps: BTreeMap<PathBuf, (u64, u64)>,
    pending: BTreeMap<String, String>,
    versions: BTreeMap<String, bae_aex_host::pipl::EffectVersion>,
    held: BTreeSet<String>,
    general: Option<PathBuf>,
}

fn version(i: &Installed) -> String {
    let v = i.descriptor.version;
    let mut name = format!("{}.{}", v.major, v.minor);
    if v.bug != 0 || v.build != 0 {
        name.push_str(&format!(".{}", v.bug));
    }
    if v.build != 0 {
        name.push_str(&format!(".{}", v.build));
    }
    name
}

/// A category alone is never a vendor. Group only an independently
/// identifiable suite. Otherwise the file is the unit of removal.
fn identify(i: &Installed) -> (String, Option<&'static str>) {
    let name = i.descriptor.match_name.as_str();
    if name.starts_with("S_")
        && i.path
            .ancestors()
            .skip(1)
            .filter_map(Path::file_name)
            .any(|n| {
                n.to_string_lossy()
                    .to_ascii_lowercase()
                    .contains("sapphire")
            })
        && category(&i.descriptor.category).starts_with("Sapphire")
    {
        return ("suite:Sapphire".into(), Some("Sapphire"));
    }
    (format!("effect:{name}"), None)
}

impl Index {
    pub(crate) fn attach(&mut self, list: Discoveries, dirs: &bae_platform::AppDirs) {
        self.list = Some(list);
        self.own = dirs.own_folders(bae_platform::OwnFolder::PlugIns);
    }

    fn external(&self, path: &Path) -> bool {
        !self.own.iter().any(|root| path.starts_with(root))
    }

    pub(super) fn scan(&self, folders: &[PathBuf], startup: &crate::startup::Startup) -> Found {
        let Some(list) = &self.list else {
            return scan_if(folders, |path| startup.enabled(path));
        };
        let view = list.get();
        let packages = crate::PLUGGED.lock().clone();
        let mut files = self.files.lock();
        files.folders = folders.to_vec();
        files.stamps.clear();
        let mut found = scan_if(folders, |path| {
            if self.external(path) && !packages.iter().any(|p| path.starts_with(p)) {
                if view.skip(NATIVE, path) {
                    return false;
                }
                files.stamps.insert(path.to_owned(), stamp(path));
            }
            startup.enabled(path)
        });
        // A moved file can be identified only after reading its static descriptor.
        if !view.removed.is_empty() {
            let removed: BTreeSet<_> = view
                .removed
                .iter()
                .flat_map(|p| p.effects.iter().map(|(key, _)| key.as_str()))
                .collect();
            let keep = |i: &Installed| {
                !files.stamps.contains_key(&i.path)
                    || (!removed.contains(i.descriptor.match_name.as_str())
                        && !view.excluded(&identify(i).0))
            };
            found.effects.retain(keep);
            found.others.retain(keep);
            let keep_file = |path: &Path| {
                !files.stamps.contains_key(path) || !view.excluded(&Product::file(NATIVE, path).id)
            };
            found.unread.retain(|(p, _)| keep_file(p));
            found.general.retain(|p| keep_file(p));
            found.fx_console = found.fx_console.filter(|p| keep_file(p));
        }
        files.general.clone_from(&found.fx_console);
        // Preserve the registered implementation for every update not selected.
        files.held = files
            .pending
            .keys()
            .filter_map(|id| files.rows.get(id))
            .filter(|row| !view.excluded(&row.id))
            .flat_map(|row| row.effects.iter().map(|(key, _)| key.clone()))
            .collect();
        found
            .effects
            .retain(|i| !files.held.contains(i.descriptor.match_name.as_str()));
        found
            .others
            .retain(|i| !files.held.contains(i.descriptor.match_name.as_str()));
        found
    }

    pub(super) fn held(&self) -> BTreeSet<String> {
        self.files.lock().held.clone()
    }

    pub(super) fn keep(
        &self,
        found: &[Installed],
        general: &[PathBuf],
        registries: &bae_plugin::AppEffectRegistries,
    ) {
        if self.list.is_none() {
            return;
        }
        let mut files = self.files.lock();
        let mut rows = BTreeMap::<String, Product>::new();
        if let Some(path) = &files.general
            && files.stamps.contains_key(path)
        {
            let item = Product::file(NATIVE, path);
            rows.insert(item.id.clone(), item);
        }
        for id in files.pending.keys() {
            if let Some(old) = files.rows.get(id) {
                rows.insert(id.clone(), old.clone());
            }
        }
        let mut by_path = BTreeMap::new();
        for i in found {
            let d = &i.descriptor;
            let name = d.match_name.as_str();
            if !files.stamps.contains_key(&i.path)
                || !is_needed(
                    name,
                    registries.definitions.get(&registry_id(name)).as_deref(),
                )
            {
                continue;
            }
            let (id, suite) = by_path.entry(i.path.clone()).or_insert_with(|| identify(i));
            files.versions.insert(id.clone(), d.version);
            let row = rows.entry(id.clone()).or_insert_with(|| {
                let mut row = Product::file(NATIVE, &i.path);
                row.id = id.clone();
                row.name = suite.map_or_else(|| d.name.clone(), str::to_owned);
                row.version = version(i);
                if suite.is_some() {
                    row.vendor = "Boris FX".into();
                } else if let Some(folder) = i.path.parent()
                    && !files.folders.iter().any(|p| p == folder)
                    && let Some(n) = folder.file_name().and_then(|s| s.to_str())
                    && category(&d.category).eq_ignore_ascii_case(n)
                {
                    row.vendor = n.to_owned();
                }
                row
            });
            if row.files.last() != Some(&i.path) && !row.files.contains(&i.path) {
                row.files.push(i.path.clone());
            }
            if suite.is_none() && !row.effects.is_empty() {
                row.name = i
                    .path
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into();
            }
            row.effects.push((name.into(), d.name.clone()));
        }
        for path in general {
            if files.stamps.contains_key(path) && !by_path.contains_key(path) {
                let file = Product::file(NATIVE, path);
                rows.insert(file.id.clone(), file);
            }
        }
        files.rows = rows;
    }
}

impl Known {
    pub(crate) fn publish(&self) {
        let Some(list) = &self.products.list else {
            return;
        };
        let mut files = self.products.files.lock();
        let unused = self.unused();
        for failure in unused {
            if !self.products.external(&failure.path)
                || crate::PLUGGED
                    .lock()
                    .iter()
                    .any(|p| failure.path.starts_with(p))
            {
                continue;
            }
            let found = files
                .rows
                .values_mut()
                .find(|r| r.files.contains(&failure.path));
            if let Some(row) = found {
                row.problem = failure.why;
            } else {
                let mut row = Product::file(NATIVE, &failure.path);
                row.problem = failure.why;
                files.rows.insert(row.id.clone(), row);
            }
        }
        list.native(files.rows.values().cloned().collect());
        if !files.pending.is_empty() {
            list.offer(&files.pending);
        }
    }
}

impl crate::Again {
    pub fn apply_versions(&self, ids: &BTreeSet<String>) {
        self.while_scanning(|| {
            let mut files = self.known.products.files.lock();
            let paths: Vec<_> = ids
                .iter()
                .filter(|id| files.pending.contains_key(*id))
                .filter_map(|id| files.rows.get(id))
                .flat_map(|row| row.files.iter().cloned())
                .collect();
            if paths.is_empty() {
                return;
            }
            files.pending.retain(|id, _| !ids.contains(id));
            drop(files);
            crate::stay::unload(&paths);
            self.search_again();
        });
    }

    /// Compare metadata on a background thread. In particular do not start a
    /// runner to ask a changed file what version it is.
    pub fn check_versions(&self) -> bool {
        let Some(_turn) = self.turn.try_lock() else {
            return false;
        };
        let index = &self.known.products;
        let Some(list) = &index.list else {
            return false;
        };
        let view = list.get();
        let mut files = index.files.lock();
        let packages = crate::PLUGGED.lock().clone();
        let mut changed = false;
        let found = scan_if(&files.folders, |path| {
            if !index.external(path)
                || packages.iter().any(|p| path.starts_with(p))
                || view.skip(NATIVE, path)
            {
                return false;
            }
            if files.stamps.get(path) == Some(&stamp(path)) {
                return false;
            }
            changed = true;
            true
        });
        if !changed {
            return false;
        }
        let mut newer = BTreeMap::new();
        let mut added = false;
        for i in &found.effects {
            let (id, _) = identify(i);
            if view.excluded(&id) {
                continue;
            }
            let before = files
                .rows
                .get(&id)
                .or_else(|| files.rows.values().find(|r| r.files.contains(&i.path)));
            if let Some(before) = before {
                let new = version(i);
                if files
                    .versions
                    .get(&before.id)
                    .is_some_and(|v| i.descriptor.version > *v)
                {
                    newer.insert(before.id.clone(), new);
                }
            } else {
                added = true;
            }
        }
        files.pending = newer;
        let changes = list.offer(&files.pending);
        if added {
            drop(files);
            self.search_again();
            self.known.publish();
            return true;
        }
        changes
    }
}
