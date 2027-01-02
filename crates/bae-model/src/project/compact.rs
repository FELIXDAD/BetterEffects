//! A compacted copy replaces only the generation it was made from. Never append
//! to the live zip: it must survive a full disk or a crash during verification.
use super::{
    ProjectError, SavingLock,
    container::{self, Entries, ProjectDocs, Stamp},
    io_err, temp_path,
};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

static BACKUP_SUFFIX: std::sync::OnceLock<fn() -> &'static str> = std::sync::OnceLock::new();
const MARKER: &str = "checkpoints/original";
pub struct HistoryRewrite {
    path: PathBuf,
    seen: Stamp,
    id: String,
}

// A completed cleanup changes the physical package, never its logical head.
// Only bridge the exact input and output generations of a verified rewrite.
// Other processes, evicted entries and incomplete timestamps take the normal
// disk-merge path. No project-provided metadata can create such a receipt.
struct Replacement {
    path: PathBuf,
    id: String,
    before: Stamp,
    after: Stamp,
    inode: Option<super::Inode>,
}
static REPLACED: std::sync::Mutex<Vec<Replacement>> = std::sync::Mutex::new(Vec::new());

pub(super) fn same_save(path: &Path, own: &super::contents::Origin, seen: Stamp) -> bool {
    if !matches!((own.stamp, seen), (Some((_, Some(_))), Some((_, Some(_))))) {
        return false;
    }
    let file = REPLACED
        .lock()
        .unwrap()
        .iter()
        .find(|r| {
            r.path == path
                && Some(&r.id) == own.id.as_ref()
                && r.before == own.stamp
                && r.after == seen
        })
        .map(|r| r.inode);
    file.is_some_and(|inode| inode == super::inode_of(path) && container::file_id(path) == own.id)
}

impl HistoryRewrite {
    /// Capture the source before planning the cut. In particular a save that
    /// occurs while encoding checkpoints invalidates the plan.
    pub fn begin(path: &Path) -> Option<Self> {
        let seen = container::stamp(path);
        let id = container::file_id(path)?;
        Some(Self {
            path: path.to_owned(),
            seen,
            id,
        })
    }

    /// The shell supplies the current language; command-line use defaults to English.
    pub fn set_backup_suffix(name: fn() -> &'static str) {
        let _ = BACKUP_SUFFIX.set(name);
    }

    /// The original copy has a name chosen here, never supplied by a project.
    pub fn backup(&self) -> PathBuf {
        let stem = self.path.file_stem().unwrap_or_default().to_string_lossy();
        let ext = self.path.extension().unwrap_or_default().to_string_lossy();
        let key = blake3::hash(self.id.as_bytes()).to_hex();
        let suffix = BACKUP_SUFFIX
            .get()
            .map_or(" (before history cleanup)", |name| name());
        self.path
            .with_file_name(format!("{stem}{suffix}-{}.{ext}", &key[..12]))
    }

    /// Only remove our unmodified backup after a week, never a user edit.
    pub fn expire_backup(&self, docs: &mut ProjectDocs) {
        let Some(expected) = docs.read(MARKER).ok().flatten() else {
            return;
        };
        let path = self.backup();
        let Ok(m) = path.symlink_metadata() else {
            return;
        };
        // Do not repeatedly hash a large backup that its owner edited.
        static CHANGED: std::sync::Mutex<Vec<(PathBuf, Stamp)>> = std::sync::Mutex::new(Vec::new());
        let stamp = Some((m.len(), m.modified().ok()));
        if m.is_file()
            && m.modified()
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age >= Duration::from_secs(7 * 86400))
            && !CHANGED
                .lock()
                .unwrap()
                .iter()
                .any(|(p, s)| p == &path && *s == stamp)
            && let Ok(mut f) = fs::File::open(&path)
            && let Ok(hash) = blake3::Hasher::new().update_reader(&mut f)
            && container::stamp(&path) == stamp
        {
            if hash.finalize().as_bytes() == expected.as_slice() {
                let _ = fs::remove_file(path);
            } else {
                let mut changed = CHANGED.lock().unwrap();
                if changed.len() >= 64 {
                    changed.swap_remove(0);
                }
                changed.push((path, stamp));
            }
        }
    }

    #[cfg(test)]
    fn replace(&self, edits: BTreeMap<String, Vec<u8>>) -> Result<bool, ProjectError> {
        self.publish(edits, &Default::default(), false, &AtomicBool::new(false))
    }
    pub fn publish(
        &self,
        mut edits: BTreeMap<String, Vec<u8>>,
        live: &std::collections::BTreeSet<String>,
        preserve: bool,
        stop: &AtomicBool,
    ) -> Result<bool, ProjectError> {
        let path = &self.path;
        if stop.load(Ordering::Acquire) || edits.is_empty() || self.seen != container::stamp(path) {
            return Ok(false);
        }
        let Some(package) = container::open_package(path)? else {
            return Ok(false);
        };
        if container::id_of(&package).as_ref() != Some(&self.id) {
            return Ok(false);
        }
        let backup = self.backup();
        let reservation = || {
            backup
                .symlink_metadata()
                .is_ok_and(|m| m.is_file() && m.len() == 0)
        };
        let first = reservation()
            || ProjectDocs::open(path)?.read(MARKER)?.is_none()
            || (preserve && !backup.try_exists().map_err(io_err(&backup))?);
        let mut original = None;
        if package.torn
            || path
                .symlink_metadata()
                .map_err(io_err(path))?
                .file_type()
                .is_symlink()
        {
            return Ok(false);
        }
        if first {
            let tmp = temp_path(path);
            let result = (|| -> io::Result<_> {
                let mut from = fs::File::open(path)?;
                let mut to = fs::File::create_new(&tmp)?;
                io::copy(&mut from, &mut to)?;
                crate::durable::sync_file(&to)?;
                drop(to);
                let mut file = fs::File::open(&tmp)?;
                let mut hash = blake3::Hasher::new();
                hash.update_reader(&mut file)?;
                Ok(hash.finalize())
            })();
            let hash = match result {
                Ok(hash) => hash,
                Err(e) => {
                    let _ = fs::remove_file(tmp);
                    return Err(io_err(path)(e));
                }
            };
            edits.insert(MARKER.into(), hash.as_bytes().to_vec());
            original = Some(tmp);
        }
        let tmp = temp_path(path);
        let result = (|| {
            let entries = Entries {
                source: Some((path, package)),
                drop: &|n| {
                    std::str::from_utf8(n).is_ok_and(|s| {
                        let managed = s
                            .strip_prefix("checkpoints/nodes/")
                            .or_else(|| s.strip_prefix("checkpoints/data/"))
                            .is_some_and(|k| {
                                k.len() == 64 && k.bytes().all(|b| b.is_ascii_hexdigit())
                            });
                        edits.contains_key(s) || (managed && !live.contains(s))
                    })
                },
                assets: &[],
                id: &self.id,
                progress: None,
                cancel: Some(stop),
            };
            container::write(&tmp, entries, |put| {
                for (name, data) in &edits {
                    put(name, data)?;
                }
                Ok(())
            })?;
            super::fault_point()?;
            let mut docs = ProjectDocs::open(&tmp)?;
            for (name, data) in &edits {
                if docs.read(name)?.as_ref() != Some(data) {
                    return Err(ProjectError::Manifest(
                        "checkpoint verification failed".into(),
                    ));
                }
            }
            drop(docs);
            let Some(lock) = SavingLock::take(path, None) else {
                return Ok(false);
            };
            let still = || {
                !stop.load(Ordering::Acquire)
                    && container::stamp(path) == self.seen
                    && lock.is_ours()
            };
            if !still() {
                return Ok(false);
            }
            if let Some(copy) = &original {
                // Only reclaim our reserved backup name under the saving lock.
                if reservation() {
                    fs::remove_file(&backup).map_err(io_err(&backup))?;
                }
                // No replacement of an existing file, even following a crash
                // between publishing the backup and committing the new zip.
                if let Err(e) = crate::durable::publish_new(copy, &backup) {
                    if e.kind() != io::ErrorKind::AlreadyExists {
                        return Err(io_err(&backup)(e));
                    }
                    let mut hash = blake3::Hasher::new();
                    let f = fs::File::open(&backup).map_err(io_err(&backup))?;
                    hash.update_reader(f).map_err(io_err(&backup))?;
                    if hash.finalize().as_bytes() != edits[MARKER].as_slice() {
                        return Ok(false);
                    }
                }
            }
            super::sync_parent(path);
            super::fault_point()?;
            // Capture the temporary file, not the destination: a different
            // writer may replace the latter immediately after our rename.
            let after = container::stamp(&tmp);
            let inode = super::inode_of(&tmp);
            let installed =
                container::put_in_place_while(&tmp, path, &still).map_err(io_err(path))?;
            if installed {
                let mut recent = REPLACED.lock().unwrap();
                recent.retain(|r| r.path != *path);
                if recent.len() >= 32 {
                    recent.swap_remove(0);
                }
                recent.push(Replacement {
                    path: path.clone(),
                    id: self.id.clone(),
                    before: self.seen,
                    after,
                    inode,
                });
            }
            Ok(installed)
        })();
        if let Some(copy) = original {
            let _ = fs::remove_file(copy);
        }
        if !matches!(result, Ok(true)) {
            let _ = fs::remove_file(tmp);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Project,
        durable::fault::{self as disk, SyncFault},
        project::fault,
    };
    fn change() -> BTreeMap<String, Vec<u8>> {
        BTreeMap::from([("checkpoints/one".into(), vec![7; 4096])])
    }
    #[test]
    fn saving_after_our_cut_skips_the_reread_but_imports_another_writers_changes() {
        use crate::project::{contents::REREADS, sublayer_file};
        use crate::{AuthorId, CommandRegistry, loro::ExportMode};
        let edit = |p: &mut Project, name: &str| {
            CommandRegistry::with_builtins()
                .execute(
                    &mut p.stage,
                    &AuthorId::system(),
                    "prim.create",
                    serde_json::json!({"path":name,"prim_type":"Layer"}),
                )
                .unwrap();
        };
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Film.bae");
        Project::new().save_as(&file).unwrap();
        let mut first = Project::open(&file).unwrap();
        edit(&mut first, "/Before");
        edit(&mut first, "/Cut");
        first.save().unwrap();
        let mut second = Project::open(&file).unwrap();
        let layer = first.stage.sublayers().next().unwrap();
        let doc = layer.doc();
        let slim = doc
            .export(ExportMode::shallow_snapshot(&doc.oplog_frontiers()))
            .unwrap();
        let entries = BTreeMap::from([(sublayer_file(layer.id()), slim)]);
        assert!(
            HistoryRewrite::begin(&file)
                .unwrap()
                .replace(entries)
                .unwrap()
        );
        assert_ne!(
            first.origin.as_ref().unwrap().stamp,
            container::stamp(&file)
        );
        REREADS.with(|n| n.set(0));
        edit(&mut first, "/Local");
        first.save().unwrap();
        assert_eq!(REREADS.with(std::cell::Cell::get), 0);
        edit(&mut second, "/Remote");
        second.save().unwrap();
        assert!(second.stage.has_prim(&"/Local".parse().unwrap()));
        REREADS.with(|n| n.set(0));
        edit(&mut first, "/Again");
        first.save().unwrap();
        assert_eq!(REREADS.with(std::cell::Cell::get), 1);
        let reopened = Project::open(&file).unwrap();
        for path in ["/Before", "/Cut", "/Local", "/Remote", "/Again"] {
            assert!(reopened.stage.has_prim(&path.parse().unwrap()));
        }
    }

    #[test]
    fn history_rewrite_retries_an_empty_reserved_backup() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("Film.bae");
        Project::new().save_as(&file).unwrap();
        let old = fs::read(&file).unwrap();
        let rewrite = HistoryRewrite::begin(&file).unwrap();
        fs::File::create_new(rewrite.backup()).unwrap();
        assert!(rewrite.replace(change()).unwrap());
        assert_eq!(fs::read(rewrite.backup()).unwrap(), old);
    }
    #[test]
    fn history_rewrite_never_publishes_an_incomplete_package() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("A.bae");
        Project::new().save_as(&file).unwrap();
        let old = fs::read(&file).unwrap();
        let rewrite = HistoryRewrite::begin(&file).unwrap();
        disk::set_full_sync(Some(SyncFault::DiskError));
        let result = rewrite.replace(change());
        disk::set_full_sync(None);
        assert!(result.is_err());
        assert_eq!(fs::read(&file).unwrap(), old);
        for at in 0..2 {
            fault::stop_at(Some(at));
            let result = rewrite.replace(change());
            fault::stop_at(None);
            assert!(result.is_err());
            assert_eq!(fs::read(&file).unwrap(), old);
        }
        assert!(rewrite.replace(change()).unwrap());
        assert_eq!(fs::read(rewrite.backup()).unwrap(), old);
        let after = fs::read(&file).unwrap();
        assert_ne!(after, old);
        assert!(!rewrite.replace(change()).unwrap());
        assert_eq!(fs::read(file).unwrap(), after);
    }
}
