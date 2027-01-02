//! Third-party products discovered outside the package store. Paths are for
//! matching and display only. All writes go to BAE's own settings directory.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

use serde::{Deserialize, Serialize};

use crate::{AppDirs, SettingsFile, VersionedSettings, settings::LoadStatus};

pub mod incident;

pub const NATIVE: u8 = 0;
pub const SCRIPT: u8 = 1;
pub const PANEL: u8 = 2;
pub const CEP: u8 = 3;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Product {
    pub kind: u8,
    /// Namespaced identity independent of installation path and version.
    pub id: String,
    pub name: String,
    pub vendor: String,
    pub version: String,
    pub files: Vec<PathBuf>,
    /// Match name and vendor-supplied display name.
    pub effects: Vec<(String, String)>,
    #[serde(skip)]
    pub problem: String,
    #[serde(skip)]
    pub update: String,
    #[serde(skip)]
    pub updated: bool,
    #[serde(skip)]
    pub market: Option<String>,
    #[serde(skip)]
    pub from_market: bool,
}

impl Product {
    pub fn file(kind: u8, path: &Path) -> Self {
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        Self {
            kind,
            id: format!(
                "{kind}:{}",
                path.file_name().unwrap_or_default().to_string_lossy()
            ),
            name: name.into_owned(),
            files: vec![path.to_owned()],
            ..Default::default()
        }
    }

    pub fn matches(&self, words: &str) -> bool {
        words.split_whitespace().all(|word| {
            let has = |s: &str| s.to_lowercase().contains(word);
            has(&self.name)
                || has(&self.vendor)
                || self.effects.iter().any(|(key, name)| has(key) || has(name))
        })
    }
}

/// A snapshot shared by both the sidebar and the visible rows.
#[derive(Clone, Default)]
pub struct Products {
    pub active: Vec<Arc<Product>>,
    pub removed: Vec<Arc<Product>>,
    // Match name to source. Only installed and enabled packages participate.
    pub prefer_market: BTreeMap<String, bool>,
    pub corrupt: bool,
    pub error: Option<String>,
}

impl Products {
    pub fn counterpart(&self, id: &str) -> Option<&Product> {
        self.active
            .iter()
            .find(|p| p.market.as_deref() == Some(id))
            .map(AsRef::as_ref)
    }

    pub fn excluded(&self, id: &str) -> bool {
        self.removed.iter().any(|p| p.id == id)
    }

    pub fn skip(&self, kind: u8, path: &Path) -> bool {
        self.removed
            .iter()
            .any(|p| p.kind == kind && p.files.iter().any(|f| f == path))
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Disabled {
    products: Vec<Product>,
    prefer_market: BTreeMap<String, bool>,
}

impl VersionedSettings for Disabled {
    const KIND: &'static str = "removed-ae-products";
    const VERSION: u32 = 1;
}

#[derive(Default)]
struct Editor {
    file: Option<SettingsFile<Disabled>>,
    versions: Option<PathBuf>,
}

#[derive(Clone, Default)]
pub struct Discoveries {
    // Writers serialize their changes, but a disk write never blocks drawing.
    edit: Arc<Mutex<Editor>>,
    view: Arc<RwLock<Arc<Products>>>,
}

impl Discoveries {
    pub fn new(dirs: &AppDirs) -> Self {
        let file = SettingsFile::<Disabled>::new(dirs.config_file("removed-ae-products.json"));
        let loaded = file.load();
        let corrupt = matches!(loaded.status, LoadStatus::Corrupt { .. })
            || loaded
                .value
                .products
                .iter()
                .any(|p| p.id.is_empty() || p.files.is_empty() || p.kind > CEP);
        let mut view = Products {
            corrupt,
            ..Default::default()
        };
        if !corrupt {
            view.removed = loaded.value.products.into_iter().map(Arc::new).collect();
            view.prefer_market = loaded.value.prefer_market;
        }
        Self {
            edit: Arc::new(Mutex::new(Editor {
                file: Some(file),
                versions: Some(dirs.cache.join("ae-versions.json")),
            })),
            view: Arc::new(RwLock::new(Arc::new(view))),
        }
    }

    pub fn get(&self) -> Arc<Products> {
        self.view.read().unwrap().clone()
    }

    fn change(&self, f: impl FnOnce(&mut Products, &mut Editor)) {
        let mut edit = self.edit.lock().unwrap();
        let mut next = (*self.get()).clone();
        f(&mut next, &mut edit);
        *self.view.write().unwrap() = Arc::new(next);
    }

    /// The scanner owns only its part of the list. A stale scan can never
    /// bring back an item removed while the scan was in progress.
    pub fn publish(&self, kinds: &[u8], rows: Vec<Product>) {
        self.change(|next, _| {
            next.active.retain(|p| !kinds.contains(&p.kind));
            for row in rows {
                if !next.excluded(&row.id) {
                    next.active.push(Arc::new(row));
                }
            }
        });
    }

    /// Called only on the background discovery thread, after native registration.
    pub fn native(&self, mut rows: Vec<Product>) {
        let path = self.edit.lock().unwrap().versions.clone();
        if let Some(file) = path {
            let previous: BTreeMap<String, String> = std::fs::read(&file)
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default();
            let mut versions = previous.clone();
            for row in &mut rows {
                if row.version.is_empty() || !row.problem.is_empty() {
                    continue;
                }
                let old = versions.insert(row.id.clone(), row.version.clone());
                row.updated = old.is_some_and(|v| v != row.version);
            }
            if previous != versions
                && let Ok(json) = serde_json::to_vec(&versions)
            {
                let _ = crate::settings::write_atomic(&file, &json);
            }
        }
        self.publish(&[NATIVE], rows);
    }

    pub fn issue(&self, path: &Path, why: &str) {
        self.change(|next, _| {
            if let Some(p) = next
                .active
                .iter_mut()
                .find(|p| p.files.iter().any(|f| f == path))
            {
                Arc::make_mut(p).problem = why.to_owned();
            }
        });
    }

    pub fn acknowledge(&self) {
        self.change(|next, _| {
            for p in &mut next.active {
                if p.updated {
                    Arc::make_mut(p).updated = false;
                }
            }
        });
    }

    /// The scanner only proposes changes. No plug-in runs in order to populate this list.
    pub fn offer(&self, newer: &BTreeMap<String, String>) -> bool {
        let mut changed = false;
        self.change(|next, _| {
            for p in &mut next.active {
                if p.kind == NATIVE {
                    let version = newer.get(&p.id).map_or("", String::as_str);
                    if p.update != version {
                        Arc::make_mut(p).update = version.into();
                        changed = true;
                    }
                }
            }
        });
        changed
    }

    /// Choose a source only for an unambiguous pair the scanner actually found.
    pub fn prefer(&self, market: Option<&str>, products: &BTreeSet<String>) -> bool {
        let mut saved = true;
        self.change(|next, edit| {
            let mut preferred = next.prefer_market.clone();
            for p in &next.active {
                if p.market.is_some()
                    && market.map_or_else(
                        || products.contains(&p.id),
                        |id| p.market.as_deref() == Some(id),
                    )
                {
                    for (name, _) in &p.effects {
                        preferred.insert(name.clone(), market.is_some());
                    }
                }
            }
            if preferred == next.prefer_market {
                return;
            }
            let Some(file) = &edit.file else { return };
            let data = Disabled {
                products: next.removed.iter().map(|p| (**p).clone()).collect(),
                prefer_market: preferred,
            };
            if let Err(e) = file.save(&data) {
                next.error = Some(e.to_string());
                saved = false;
            } else {
                next.error = None;
                next.prefer_market = data.prefer_market;
            }
        });
        saved
    }

    /// Commit the complete selection before any registry, menu or runner changes.
    pub fn set_removed(&self, ids: &BTreeSet<String>, remove: bool) -> bool {
        let mut saved = false;
        self.change(|next, edit| {
            let mut rows = next.removed.clone();
            if remove {
                rows.extend(next.active.iter().filter(|p| ids.contains(&p.id)).cloned());
            } else {
                rows.retain(|p| !ids.contains(&p.id));
            }
            if rows.len() == next.removed.len() {
                return;
            }
            let Some(file) = &edit.file else { return };
            let data = Disabled {
                products: rows.iter().map(|p| (**p).clone()).collect(),
                prefer_market: next.prefer_market.clone(),
            };
            if let Err(e) = file.save(&data) {
                next.error = Some(e.to_string());
                return;
            }
            next.corrupt = false;
            next.error = None;
            next.removed = rows;
            if remove {
                next.active.retain(|p| !ids.contains(&p.id));
            }
            saved = true;
        });
        saved
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removed_products_survive_moves_updates_and_bad_settings_without_touching_files() {
        let temp = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under_root(temp.path().join("home"));
        dirs.create_all().unwrap();
        let path = temp.path().join("Example.aex");
        std::fs::write(&path, "original").unwrap();
        let mut p = Product::file(NATIVE, &path);
        p.id = "effect:Example".into();
        p.version = "1.0".into();
        let ids = BTreeSet::from([p.id.clone()]);
        let list = Discoveries::new(&dirs);
        list.native(vec![p.clone()]);
        assert!(list.set_removed(&ids, true));
        assert!(list.get().skip(NATIVE, &path));
        assert_eq!(std::fs::read(&path).unwrap(), b"original");
        let list = Discoveries::new(&dirs);
        p.files = vec![temp.path().join("Somewhere Else.aex")];
        p.version = "2.0".into();
        list.native(vec![p.clone()]);
        assert!(list.get().active.is_empty());
        assert!(list.set_removed(&ids, false));
        list.native(vec![p.clone()]);
        assert_eq!(list.get().active[0].version, "2.0");
        assert!(list.set_removed(&ids, true));
        std::fs::write(dirs.config_file("removed-ae-products.json"), "{bad").unwrap();
        let list = Discoveries::new(&dirs);
        list.native(vec![p]);
        let s = list.get();
        assert!(s.corrupt && s.removed.is_empty());
        assert_eq!(s.active.len(), 1);
    }

    #[test]
    fn an_update_between_launches_is_reported_once() {
        let temp = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under_root(temp.path().to_owned());
        dirs.create_all().unwrap();
        let mut p = Product::file(NATIVE, Path::new("One.aex"));
        p.version = "1.0".into();
        Discoveries::new(&dirs).native(vec![p.clone()]);
        p.version = "1.2".into();
        let again = Discoveries::new(&dirs);
        again.native(vec![p]);
        assert!(again.get().active[0].updated);
        again.acknowledge();
        assert!(!again.get().active[0].updated);
    }
}
