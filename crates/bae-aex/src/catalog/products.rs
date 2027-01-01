//! Collect the product list from the normal discovery pass. Reading PiPLs
//! during an update check is safe here. Describing a file runs its code and
//! belongs to the normal scanner after the user applies the update.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use bae_aex_host::scan::{Found, Installed, scan_if, scan_indexed};
use bae_platform::discovered::{Discoveries, NATIVE, Product};
use parking_lot::Mutex;

use super::{Known, category, is_needed, registry_id, stamp};

mod watch;
use watch::Watch;

#[cfg(test)]
mod checks;

type Busy = Box<dyn Fn() -> bool + Send + Sync>;

#[derive(Clone, Default)]
pub(crate) struct Index {
    list: Option<Discoveries>,
    own: Vec<PathBuf>,
    plugins: PathBuf,
    files: Arc<Mutex<Files>>,
    busy: Arc<OnceLock<Busy>>,
}

#[derive(Default)]
struct Files {
    rows: BTreeMap<String, Product>,
    folders: Vec<PathBuf>,
    stamps: BTreeMap<PathBuf, Watch>,
    directories: Vec<(PathBuf, (u64, u64))>,
    pending: BTreeMap<String, String>,
    broken: BTreeMap<String, String>,
    versions: BTreeMap<String, bae_aex_host::pipl::EffectVersion>,
    held: BTreeSet<String>,
    general: Option<PathBuf>,
    pairs: BTreeMap<String, (String, Option<Installed>)>,
}

impl Files {
    /// Compare actual effect identifiers, never file or display names. An
    /// ambiguous collision keeps the host's normal duplicate handling.
    fn choose(
        &mut self,
        found: &mut Found,
        view: &bae_platform::discovered::Products,
        plugins: &Path,
        loaded: &[PathBuf],
    ) {
        self.pairs.clear();
        if loaded.is_empty() || found.others.is_empty() {
            return;
        }
        let package = |p: &Path| {
            if !loaded.iter().any(|root| p.starts_with(root)) {
                return None;
            }
            Some(
                p.strip_prefix(plugins)
                    .ok()?
                    .components()
                    .next()?
                    .as_os_str()
                    .to_str()?
                    .to_owned(),
            )
        };
        let mut candidates = BTreeMap::new();
        for (i, copy) in found.others.iter().enumerate() {
            candidates
                .entry(copy.descriptor.match_name.clone())
                .and_modify(|slot| *slot = None)
                .or_insert(Some(i));
        }
        for active in &mut found.effects {
            let name = &active.descriptor.match_name;
            let Some(&Some(i)) = candidates.get(name) else {
                continue;
            };
            let other = &mut found.others[i];
            let (id, current) = if let Some(id) = package(&active.path)
                && self.stamps.contains_key(&other.path)
            {
                (id, true)
            } else if let Some(id) = package(&other.path)
                && self.stamps.contains_key(&active.path)
            {
                (id, false)
            } else {
                continue;
            };
            let selected = view
                .prefer_market
                .get(name.as_str())
                .copied()
                .unwrap_or(current);
            if selected != current {
                std::mem::swap(active, other);
            }
            self.pairs.insert(
                active.descriptor.match_name.as_str().to_owned(),
                (id, selected.then(|| other.clone())),
            );
        }
    }

    fn waiting(&self) -> impl Iterator<Item = &Product> {
        self.pending
            .keys()
            .chain(self.broken.keys())
            .filter_map(|id| self.rows.get(id))
    }

    fn watch(&mut self, dirs: Vec<PathBuf>) {
        self.directories = dirs
            .into_iter()
            .map(|path| {
                let at = stamp(&path);
                (path, at)
            })
            .collect();
    }

    fn changed(&self) -> bool {
        self.directories.iter().any(|(p, old)| stamp(p) != *old)
            || self.stamps.iter().any(|(p, old)| old.changed(p))
    }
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
                    .split_ascii_whitespace()
                    .any(|part| part.eq_ignore_ascii_case("Sapphire"))
            })
        && category(&i.descriptor.category)
            .split_ascii_whitespace()
            .next()
            == Some("Sapphire")
    {
        return ("suite:Sapphire".into(), Some("Sapphire"));
    }
    (format!("effect:{name}"), None)
}

impl Index {
    pub(crate) fn attach(&mut self, list: Discoveries, dirs: &bae_platform::AppDirs) {
        self.list = Some(list);
        self.plugins.clone_from(&dirs.user_plugins);
        self.own = dirs.own_folders(bae_platform::OwnFolder::PlugIns);
    }

    /// Called only on the scanner thread, without holding the index lock.
    pub(crate) fn wait_idle(&self) {
        while self.busy.get().is_some_and(|busy| busy()) {
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// The pre-0.2.18 cache knows only the directory stamp. Promote matching
    /// entries once, without retrying failures or invalidating suite names.
    pub(super) fn upgrade(&self, cache: &mut super::Cache) {
        let files = self.files.lock();
        for (path, file) in &files.stamps {
            if file.root == file.at {
                continue;
            }
            let mut promote = |old: &mut (u64, u64)| {
                if *old == file.root {
                    *old = file.at;
                    cache.changed = true;
                }
            };
            if let Some(entry) = cache.files.get_mut(path) {
                promote(&mut entry.stamp);
            }
            if let Some(entry) = cache.general.get_mut(path) {
                promote(&mut entry.stamp);
            }
            if let Some(entry) = cache.crashes.get_mut(path) {
                promote(&mut entry.stamp);
            }
            if let Some(entry) = cache.silent.get_mut(path) {
                promote(entry);
            }
        }
    }

    /// Reuse the discovery snapshot for every effect in this file. The
    /// persistent cache and the live registry must agree on bundle changes.
    pub(super) fn stamp(&self, path: &Path) -> (u64, u64) {
        if self.list.is_some()
            && let Some(file) = self.files.lock().stamps.get(path)
        {
            return file.at;
        }
        stamp(path)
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
        files.pending.retain(|id, _| !view.excluded(id));
        files.broken.retain(|id, _| !view.excluded(id));
        let mut directories = Vec::new();
        let mut found = scan_indexed(
            folders,
            |path| {
                if self.external(path) && !packages.iter().any(|p| path.starts_with(p)) {
                    if view.skip(NATIVE, path) {
                        return false;
                    }
                    files.stamps.insert(path.to_owned(), Watch::read(path));
                }
                startup.enabled(path)
            },
            &mut directories,
        );
        files.watch(directories);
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
        files.choose(&mut found, &view, &self.plugins, &packages);
        files.general.clone_from(&found.fx_console);
        // Preserve the registered implementation for every update not selected.
        files.held = files
            .pending
            .keys()
            .chain(files.broken.keys())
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
        if !files.held.is_empty() {
            let waiting = |path: &Path| files.waiting().any(|r| r.files.iter().any(|p| p == path));
            found.unread.retain(|(path, _)| !waiting(path));
            found.skipped.retain(|e| !waiting(&e.path));
            found.general.retain(|p| !waiting(p));
            found.effects.retain(|i| !waiting(&i.path));
            found.others.retain(|i| !waiting(&i.path));
        }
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
        for old in files.waiting() {
            rows.insert(old.id.clone(), old.clone());
        }
        let mut by_path = BTreeMap::new();
        let pairs = std::mem::take(&mut files.pairs);
        for item in found {
            let pair = pairs.get(item.descriptor.match_name.as_str());
            let i = pair
                .and_then(|(_, external)| external.as_ref())
                .unwrap_or(item);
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
                if let Some((id, inactive)) = pair {
                    row.market = Some(id.clone());
                    row.from_market = inactive.is_some();
                }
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
        list.native(
            files
                .rows
                .values()
                .map(|row| {
                    let mut item = row.clone();
                    if let Some(why) = files.broken.get(&item.id) {
                        item.problem.clone_from(why);
                    }
                    item
                })
                .collect(),
        );
        if !files.pending.is_empty() {
            list.offer(&files.pending);
        }
    }
}

impl crate::Again {
    /// Install the application's playback and export probe once for all
    /// scanner handles. Capture the application weakly so shutdown can proceed.
    pub fn watch_busy(&self, is_busy: impl Fn() -> bool + Send + Sync + 'static) {
        let _ = self.known.products.busy.set(Box::new(is_busy));
    }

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
            if let Some(list) = &self.known.products.list
                && !list.prefer(None, ids)
            {
                return;
            }
            files.pending.retain(|id, _| !ids.contains(id));
            drop(files);
            self.known.products.wait_idle();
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
        if !files.changed() {
            return false;
        }
        let folders = files.folders.clone();
        let mut directories = Vec::new();
        let packages = crate::PLUGGED.lock().clone();
        let mut changed = BTreeSet::new();
        let found = scan_indexed(
            &folders,
            |path| {
                if !index.external(path)
                    || packages.iter().any(|p| path.starts_with(p))
                    || view.skip(NATIVE, path)
                {
                    return false;
                }
                if files.stamps.get(path).is_some_and(|old| !old.changed(path)) {
                    return false;
                }
                files.stamps.insert(path.to_owned(), Watch::read(path));
                changed.insert(path.to_owned());
                true
            },
            &mut directories,
        );
        files.watch(directories);
        files.stamps.retain(|p, _| p.exists());
        if changed.is_empty() {
            return false;
        }
        let mut newer = files.pending.clone();
        let mut added = false;
        let mut broken = files.broken.clone();
        for row in files
            .rows
            .values()
            .filter(|row| row.files.iter().any(|p| changed.contains(p)))
        {
            newer.remove(&row.id);
            broken.remove(&row.id);
            if let Some(e) = found.skipped.iter().find(|e| row.files.contains(&e.path)) {
                broken.insert(row.id.clone(), e.why.clone());
            }
        }
        for path in found
            .general
            .iter()
            .chain(found.unread.iter().map(|(p, _)| p))
            .chain(found.fx_console.iter())
        {
            if !files.rows.values().any(|row| row.files.contains(path)) {
                added = true;
            }
        }
        for entry in &found.skipped {
            if !files
                .rows
                .values()
                .any(|row| row.files.contains(&entry.path))
            {
                added = true;
            }
        }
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
        let failures = files.broken != broken;
        files.broken = broken;
        if !added && !failures {
            return list.offer(&files.pending);
        }
        drop(files);
        if added {
            self.search_again();
        }
        self.known.publish();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bae_aex_host::{binary, testing};
    use bae_platform::AppDirs;
    use bae_plugin::AppEffectRegistries;

    #[test]
    fn only_a_confirmed_suite_shares_a_row_and_only_selected_updates_move() {
        let temp = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under_root(temp.path().join("home"));
        let list = Discoveries::new(&dirs);
        let mut index = Index::default();
        index.attach(list, &dirs);
        let registry = AppEffectRegistries {
            definitions: Arc::new(bae_app::Registry::default()),
            effects: Arc::new(bae_app::Registry::default()),
        };
        let suite = temp.path().join("Sapphire");
        let items: Vec<_> = ["S_One", "S_Two", "S_Three", "Example"]
            .into_iter()
            .map(|name| {
                let path = suite.join(format!("{name}.plugin"));
                testing::effect_bundle(&path, name, name, 1);
                let mut d = binary::read_plugin(&path).unwrap().effects.remove(0);
                if name != "S_Three" {
                    d.category = "Sapphire Render".into();
                }
                index
                    .files
                    .lock()
                    .stamps
                    .insert(path.clone(), Watch::read(&path));
                Installed {
                    path,
                    descriptor: d,
                    effect: 0,
                    in_ae: false,
                }
            })
            .collect();
        index.keep(&items, &[], &registry);
        let mut files = index.files.lock();
        assert_eq!(files.rows.len(), 3);
        assert_eq!(files.rows["suite:Sapphire"].effects.len(), 2);
        for id in ["suite:Sapphire", "effect:S_Three"] {
            files.pending.insert(id.into(), "2.0".into());
        }
        files.pending.remove("suite:Sapphire");
        drop(files);
        index.keep(&[], &[], &registry);
        let files = index.files.lock();
        assert_eq!(files.rows.len(), 1);
        assert_eq!(files.rows["effect:S_Three"].version, "1.0");
    }

    #[test]
    fn focus_probe_only_reads_metadata_and_sees_nested_installs() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let mut files = Files::default();
        for n in 0..1000 {
            let path = root.join(format!("{n}.aex"));
            std::fs::write(&path, "test").unwrap();
            files.stamps.insert(path.clone(), Watch::read(&path));
        }
        let nested = root.join("vendor");
        std::fs::create_dir(&nested).unwrap();
        files.watch(vec![root.to_owned(), nested.clone()]);
        let start = std::time::Instant::now();
        assert!(!files.changed());
        eprintln!(
            "1000 installed files, warm metadata check: {:?}",
            start.elapsed()
        );
        std::fs::write(root.join("999.aex"), "longer").unwrap();
        assert!(files.changed());
        let file = root.join("999.aex");
        files.stamps.insert(file.clone(), Watch::read(&file));
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(nested.join("new.aex"), "new").unwrap();
        assert!(files.changed());
    }
}
