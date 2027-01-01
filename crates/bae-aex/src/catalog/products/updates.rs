//! A product remains on its registered version until the installer has
//! stopped writing and the user has accepted a complete replacement.

use super::*;
use bae_platform::discovered::Products;
use std::time::Instant;

const QUIET: Duration = Duration::from_secs(10);

pub(super) fn failure(why: &str) -> String {
    format!("New version could not be opened. {why}")
}

#[derive(Default)]
pub(super) struct Edit {
    // Only the files the installer touched. Unchanged effects keep their
    // individual versions, which need not match other effects in the suite.
    pub(super) files: BTreeMap<PathBuf, Result<Vec<Installed>, String>>,
    due: Option<Instant>,
}

impl Files {
    /// A renamed or added suite member belongs to the existing product only
    /// if its static descriptor independently identifies that product.
    pub(super) fn observe(
        &mut self,
        changed: &BTreeSet<PathBuf>,
        found: &Found,
        view: &Products,
        now: Instant,
    ) -> bool {
        if changed.is_empty() {
            return false;
        }
        let mut entries = BTreeMap::<&Path, Vec<Installed>>::new();
        for effect in found.effects.iter().chain(&found.others) {
            if changed.contains(&effect.path) {
                entries
                    .entry(&effect.path)
                    .or_default()
                    .push(effect.clone());
            }
        }
        let mut added = false;
        for path in changed {
            let items = entries.remove(path.as_path()).unwrap_or_default();
            let id = self
                .rows
                .values()
                .find(|row| row.files.contains(path))
                .map(|r| r.id.clone())
                .or_else(|| {
                    self.edits
                        .iter()
                        .find(|(_, e)| e.files.contains_key(path))
                        .map(|(id, _)| id.clone())
                })
                .or_else(|| items.first().map(|i| identify(i).0));
            if id.as_ref().is_some_and(|id| view.excluded(id)) {
                continue;
            }
            let skipped = found.skipped.iter().find(|e| e.path == *path);
            let Some(row) = id.as_ref().and_then(|id| self.rows.get(id)) else {
                added |= !items.is_empty()
                    || skipped.is_some()
                    || found.general.contains(path)
                    || found.unread.iter().any(|(p, _)| p == path)
                    || found.fx_console.as_ref() == Some(path);
                continue;
            };
            if row.effects.is_empty() {
                added = true;
                continue;
            }
            self.pending.remove(&row.id);
            self.broken.remove(&row.id);
            let edit = self.edits.entry(row.id.clone()).or_default();
            edit.due = Some(now + QUIET);
            if !self.stamps.contains_key(path) {
                edit.files.remove(path);
            } else if items.is_empty() {
                let why = skipped.map_or(bae_aex_host::scan::NO_EFFECT, |e| e.why.as_str());
                edit.files.insert(path.clone(), Err(why.to_owned()));
            } else {
                edit.files.insert(path.clone(), Ok(items));
            }
        }
        added
    }

    pub(super) fn next_check(&self) -> Option<Instant> {
        self.edits.values().filter_map(|edit| edit.due).min()
    }

    /// The caller has just rechecked metadata. Return only products whose
    /// last file disappeared, so the scanner can unregister them at idle.
    pub(super) fn settle(&mut self, now: Instant) -> Vec<PathBuf> {
        let mut removed = Vec::new();
        self.edits.retain(|id, edit| {
            let Some(row) = self.rows.get(id) else {
                return false;
            };
            if edit.due.is_none_or(|due| now < due) {
                return true;
            }
            edit.due = None;
            if edit.files.is_empty() && row.files.iter().all(|p| !self.stamps.contains_key(p)) {
                removed.extend(row.files.iter().cloned());
                return false;
            }
            if let Some(why) = edit.files.values().find_map(|file| file.as_ref().err()) {
                self.broken.insert(id.clone(), failure(why));
                return true;
            }
            let mut newer = None;
            for item in edit.files.values().flatten().flatten() {
                let d = &item.descriptor;
                let Some(old) = self.versions.get(d.match_name.as_str()) else {
                    continue;
                };
                if d.version < *old {
                    return true;
                }
                if d.version > *old {
                    newer.get_or_insert(item);
                }
            }
            if let Some(item) = newer {
                self.pending.insert(id.clone(), version(item));
            }
            true
        });
        removed
    }
}

impl crate::Again {
    /// At most one timer per scanner, and none on an unchanged installation.
    /// Do not hold the scan lock during the installer's quiet period.
    pub(crate) fn schedule_check(&self) {
        let mut files = self.known.products.files.lock();
        if files.scheduled || files.next_check().is_none() {
            return;
        }
        files.scheduled = true;
        let scanner = self.clone();
        let start = std::thread::Builder::new()
            .name("bae-aex-update".into())
            .spawn(move || {
                loop {
                    let due = {
                        let mut files = scanner.known.products.files.lock();
                        let Some(due) = files.next_check() else {
                            files.scheduled = false;
                            return;
                        };
                        due
                    };
                    std::thread::sleep(due.saturating_duration_since(Instant::now()));
                    let _turn = scanner.turn.lock();
                    if scanner.check_locked() {
                        bae_gpu::warm_up::request_redraw();
                    }
                }
            });
        if start.is_err() {
            files.scheduled = false;
        }
    }
}
