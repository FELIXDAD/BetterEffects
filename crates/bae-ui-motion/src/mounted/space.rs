//! Only BAE-owned, marked directories below the configured disk cache.
use super::*;
use std::fs;
use std::time::SystemTime;

const RESERVE: u64 = 10_000_000_000;
const MARK: &str = ".bae-originals";
const EXPIRES: Duration = Duration::from_secs(30 * 86400);

fn shortage(free: Option<u64>, need: u64) -> u64 {
    free.map_or(u64::MAX, |free| {
        RESERVE.saturating_add(need).saturating_sub(free)
    })
}

pub(super) fn missing(dir: &Path, need: u64) -> u64 {
    shortage(bae_platform::disk::available_bytes(dir), need)
}

pub(super) fn explain(ui: &mut egui::Ui, bytes: u64) {
    if let Some(text) = warning(bytes) {
        ui.label(text);
    }
}

pub(super) fn warning(bytes: u64) -> Option<String> {
    use bae_ui::tr;
    if bytes == u64::MAX {
        Some(tr("Could not check free disk space.").to_owned())
    } else if bytes != 0 {
        let amount = format!("{:.2}", bytes.div_ceil(10_000_000) as f64 / 100.);
        Some(tr("Free another {gb} GB to copy the originals.").replace("{gb}", &amount))
    } else {
        None
    }
}

fn base(preview: &Path) -> PathBuf {
    preview.with_file_name("BAE Originals")
}

impl Mounted {
    pub fn uses_cache(&self, preview: &Path) -> bool {
        self.0.cache.parent() == Some(base(preview).as_path())
    }

    pub fn clear_cache(active: Option<&Self>, preview: &Path) {
        let root = base(preview);
        let core = active
            .filter(|m| m.uses_cache(preview))
            .map(|m| m.0.clone());
        if let Some(core) = &core {
            let mut s = core.state.lock();
            s.choice.started = true;
            s.choice.done = 0;
            s.clearing = true;
        }
        std::thread::spawn(move || {
            let _guard = core.as_ref().map(|c| c.writer.lock());
            clean(&root, true);
            if let Some(core) = &core {
                let mut s = core.state.lock();
                s.clearing = false;
                s.choice.started = true;
            }
        });
    }
}

pub(super) fn visit(dir: &Path) {
    if dir.join(MARK).symlink_metadata().is_ok_and(|m| m.is_file()) {
        let _ = mark(dir);
    }
    if let Some(parent) = dir.parent() {
        clean(parent, false);
    }
}

pub(super) fn mark(dir: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    let path = dir.join(MARK);
    if path.symlink_metadata().is_ok_and(|m| !m.is_file()) {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    fs::File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?
        .set_modified(SystemTime::now())
}

/// A contact sheet shares local lookups, never the disk lease.
#[derive(Clone, Debug, Default)]
pub struct AgentCopies(Arc<Mutex<Index>>);

#[derive(Debug, Default)]
struct Index {
    current: Option<PathBuf>,
    version: Option<(PathBuf, u64, SystemTime)>,
    paths: std::collections::HashMap<bae_model::PrimPath, Option<PathBuf>>,
    #[cfg(test)]
    scans: usize,
}

#[derive(Debug)]
struct Offline {
    agent: AgentCopies,
    dir: PathBuf,
    revision: u64,
    guard: std::sync::OnceLock<Option<Lease>>,
}

impl bae_render::OfflineCopy for Offline {
    fn find(&self, asset: &bae_model::PrimView<'_>) -> Option<PathBuf> {
        self.guard.get_or_init(|| lease(&self.dir).ok()).as_ref()?;
        let stamp = self
            .dir
            .join(MARK)
            .metadata()
            .and_then(|m| m.modified())
            .ok()?;
        let version = (self.dir.clone(), self.revision, stamp);
        let mut index = self.agent.0.lock();
        if index.version.as_ref() != Some(&version) {
            index.paths.clear();
            index.version = Some(version);
        }
        if let Some(found) = index.paths.get(asset.path()) {
            return found.clone();
        }
        #[cfg(test)]
        {
            index.scans += 1;
        }
        let path = FootagePlan::local_copy(asset, &self.dir);
        index.paths.insert(asset.path().clone(), path.clone());
        path
    }

    fn used(&self) -> bool {
        self.guard.get().is_some()
    }
}

impl AgentCopies {
    /// Team links can be untitled. Pin the fallback to that session only.
    pub fn follow(&self, active: Option<&Mounted>) {
        self.0.lock().current = active.map(|m| m.0.cache.clone());
    }

    pub fn active(&self, stage: &Stage, files: &mut bae_render::AssetFiles) -> bool {
        let Some(dir) = self.0.lock().current.clone() else {
            return false;
        };
        self.resolve(stage, &dir, files);
        true
    }

    #[cfg(test)]
    pub(super) fn scans(&self) -> usize {
        self.0.lock().scans
    }

    pub fn prepare(
        &self,
        stage: &Stage,
        project: &Path,
        preview: &Path,
        files: &mut bae_render::AssetFiles,
    ) {
        self.resolve(stage, &project_cache(preview, project), files);
    }

    pub(super) fn resolve(&self, stage: &Stage, dir: &Path, files: &mut bae_render::AssetFiles) {
        files.when_offline(Offline {
            agent: self.clone(),
            dir: dir.to_owned(),
            revision: stage.revision(),
            guard: Default::default(),
        });
    }
}

const CLEAR: &str = ".clear-after-render";

#[derive(Debug)]
pub(super) struct Lease(PathBuf, Option<fs::File>);

pub(super) fn lease(dir: &Path) -> std::io::Result<Lease> {
    let file = marker(dir)?;
    file.try_lock_shared()?;
    Ok(Lease(dir.to_owned(), Some(file)))
}

fn marker(dir: &Path) -> std::io::Result<fs::File> {
    let path = dir.join(MARK);
    if !dir.symlink_metadata()?.is_dir() || !path.symlink_metadata()?.is_file() {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    fs::File::options().read(true).write(true).open(path)
}

impl Drop for Lease {
    fn drop(&mut self) {
        drop(self.1.take());
        if self.0.join(CLEAR).is_file() {
            remove(&self.0, false);
        }
    }
}

fn remove(dir: &Path, defer: bool) {
    let Ok(file) = marker(dir) else { return };
    // Record the request before trying the exclusive lock so the last
    // reader cannot miss a concurrent purge between unlock and exit.
    if defer {
        let _ = fs::File::create_new(dir.join(CLEAR));
    }
    if file.try_lock().is_ok() {
        let _ = fs::remove_dir_all(dir);
    }
}

pub(super) fn clean(root: &Path, all: bool) {
    if !root.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return;
    }
    let Ok(items) = fs::read_dir(root) else {
        return;
    };
    for entry in items.flatten() {
        let name = entry.file_name();
        let name = name.as_encoded_bytes();
        if name.len() != 64
            || !name.iter().all(u8::is_ascii_hexdigit)
            || !entry.file_type().is_ok_and(|t| t.is_dir())
        {
            continue;
        }
        let dir = entry.path();
        let Ok(marker) = dir.join(MARK).symlink_metadata() else {
            continue;
        };
        let expired = marker
            .modified()
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age >= EXPIRES);
        if marker.is_file() && (all || expired || dir.join(CLEAR).is_file()) {
            remove(&dir, all);
        }
    }
}

pub(super) fn project_cache(preview: &Path, project: &Path) -> PathBuf {
    base(preview).join(key(project.as_os_str().as_encoded_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn moving_the_preview_cache_also_moves_the_originals() {
        let project = Path::new("Film.bae");
        let preview = Path::new("custom").join("BAE Preview Frames");
        let path = project_cache(&preview, project);
        assert!(path.starts_with(Path::new("custom").join("BAE Originals")));
        assert!(!path.starts_with(preview));
    }

    #[test]
    fn reserve_is_checked_before_copying_and_again_for_each_block() {
        assert_eq!(shortage(Some(RESERVE + 9), 10), 1);
        assert_eq!(shortage(Some(RESERVE + 10), 10), 0);
        assert_eq!(shortage(Some(RESERVE - 1), 0), 1);
        assert_ne!(shortage(None, 1), 0);
    }

    #[test]
    fn cleanup_preserves_unmarked_files_and_only_expires_inactive_projects() {
        let root = tempfile::tempdir().unwrap();
        let make = |name: &str, days: u64| {
            let path = root.path().join(key(name.as_bytes()));
            fs::create_dir(&path).unwrap();
            let marker = fs::File::create(path.join(".bae-originals")).unwrap();
            marker
                .set_modified(std::time::SystemTime::now() - Duration::from_secs(days * 86400))
                .unwrap();
            path
        };
        let old = make("old", 31);
        let current = make("current", 29);
        let other = root.path().join(key(b"unrelated"));
        fs::create_dir(&other).unwrap();
        clean(root.path(), false);
        assert!(!old.exists() && current.exists() && other.exists());
        clean(root.path(), true);
        assert!(!current.exists() && other.exists());
    }
}
