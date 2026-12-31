//! Compact only a detached copy of a completed save. A frontier can never
//! advance past the intersection of the editors' durable receipts.
use super::{History, archive};
use crate::{DocKey, Line, SyncError};
use bae_model::{
    SublayerId,
    loro::{ExportMode, ID, LoroDoc, VersionVector},
    project::{HistoryRewrite, ProjectDocs},
};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

/// Only optional maintenance jobs register here, never a save or a log fold.
/// Register before handing the work to a thread so a fast reopen can cancel it.
pub struct Cleanup {
    path: std::path::PathBuf,
    stop: Arc<AtomicBool>,
}
static TASKS: Mutex<Vec<(std::path::PathBuf, Weak<AtomicBool>)>> = Mutex::new(Vec::new());

impl Cleanup {
    pub fn new(path: &Path) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let mut tasks = TASKS.lock().unwrap();
        tasks.retain(|(file, flag)| {
            if file == path
                && let Some(previous) = flag.upgrade()
            {
                previous.store(true, Ordering::Release);
            }
            file != path && flag.strong_count() > 0
        });
        tasks.push((path.to_owned(), Arc::downgrade(&stop)));
        Self {
            path: path.to_owned(),
            stop,
        }
    }

    pub fn cancel(path: &Path) {
        for (file, flag) in TASKS.lock().unwrap().iter() {
            if file == path
                && let Some(active) = flag.upgrade()
            {
                active.store(true, Ordering::Release);
            }
        }
    }

    pub fn cancelled(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    pub fn finish(&self, now: i64, limit: usize) -> Result<CompactResult, SyncError> {
        run(&self.path, now, limit, false, &self.stop)
    }
}

fn boundary(doc: &LoroDoc, safe: &VersionVector, cutoff: i64) -> Result<VersionVector, SyncError> {
    let mut floor = doc.shallow_since_vv().to_vv();
    for (&peer, &end) in safe.iter() {
        let mut cursor = end;
        let first = floor.get(&peer).copied().unwrap_or_default();
        while cursor > first {
            let Some(c) = doc.try_get_change(ID::new(peer, cursor - 1))? else {
                break;
            };
            if c.timestamp > 0 && c.timestamp <= cutoff {
                floor.insert(peer, cursor);
                break;
            }
            cursor = c.id.counter;
        }
    }
    close_floor(doc, safe, floor)
}

// A writer can have an earlier clock than its dependencies. An incomplete
// vector must move back, never forward into unconfirmed or recent changes.
fn close_floor(
    doc: &LoroDoc,
    safe: &VersionVector,
    mut cut: VersionVector,
) -> Result<VersionVector, SyncError> {
    let f = doc.try_vv_to_frontiers(&cut)?;
    if doc.try_frontiers_to_vv(&f)?.as_ref() == Some(&cut) {
        return Ok(cut);
    }
    let base = doc.shallow_since_vv().to_vv();
    let mut pivot = (u64::MAX, u64::MAX);
    for span in cut.get_missing_span(safe) {
        let start = span.counter.start;
        let c = doc
            .try_get_change(ID::new(span.peer, start))?
            .ok_or_else(|| SyncError::Crdt("missing history boundary".into()))?;
        pivot = pivot.min((
            u64::from(c.lamport) + (start - c.id.counter) as u64,
            span.peer,
        ));
    }
    // Like a transmission prefix, ordered by (Lamport, peer). Keep whole
    // transactions. Never ask an already shallow document for a removed op.
    for span in base.get_missing_span(&cut) {
        let (mut l, mut r) = (span.counter.start, span.counter.end);
        while l < r {
            let at = l + (r - l) / 2;
            let c = doc
                .try_get_change(ID::new(span.peer, at))?
                .ok_or_else(|| SyncError::Crdt("missing history prefix".into()))?;
            if (u64::from(c.lamport) + (at - c.id.counter) as u64, span.peer) < pivot {
                l = at + 1;
            } else {
                r = at;
            }
        }
        if l < span.counter.end
            && let Some(c) = doc.try_get_change(ID::new(span.peer, l))?
        {
            l = c.id.counter.max(span.counter.start);
        }
        if l > 0 {
            cut.insert(span.peer, l);
        } else {
            cut.remove(&span.peer);
        }
    }
    let f = doc.try_vv_to_frontiers(&cut)?;
    if doc.try_frontiers_to_vv(&f)?.as_ref() != Some(&cut) {
        return Ok(base);
    }
    Ok(cut)
}

fn snapshot(doc: &LoroDoc, cut: &VersionVector) -> Result<Vec<u8>, SyncError> {
    let f = doc.try_vv_to_frontiers(cut)?;
    if doc.try_frontiers_to_vv(&f)?.as_ref() != Some(cut) {
        return Err(SyncError::Crdt("incomplete checkpoint frontier".into()));
    }
    Ok(doc.export(ExportMode::shallow_snapshot(&f))?)
}

/// Choose a later cut only when the time window by itself exceeds the
/// byte budget. Search by change, without ever cutting a transaction in two.
fn compact(
    doc: &LoroDoc,
    safe: &VersionVector,
    cutoff: i64,
    size: usize,
) -> Result<Option<LoroDoc>, SyncError> {
    let floor = doc.shallow_since_vv().to_vv();
    if safe.is_empty() || !safe.includes_vv(&floor) || safe == &floor {
        return Ok(None);
    }
    let cut = boundary(doc, safe, cutoff)?;
    let mut candidate = if cut == floor {
        None
    } else {
        Some(snapshot(doc, &cut)?)
    };
    let kept = candidate.as_ref().map_or(size, Vec::len);
    if kept > 20 << 20 {
        let baseline = doc.export(ExportMode::state_only(None))?.len();
        let limit = baseline + (baseline * 2).max(20 << 20);
        if kept > limit {
            let mut changes = Vec::new();
            for (&peer, &end) in safe.iter() {
                let start = cut.get(&peer).copied().unwrap_or_default();
                let mut cursor = end;
                while cursor > start {
                    let Some(c) = doc.try_get_change(ID::new(peer, cursor - 1))? else {
                        return Ok(None);
                    };
                    changes.push((c.lamport, peer, cursor));
                    cursor = c.id.counter;
                }
            }
            use bae_model::ColdSort as _;
            changes.cold_sort();
            let (mut lo, mut hi) = (0, changes.len());
            while lo < hi {
                let mid = lo + (hi - lo) / 2;
                let mut next = cut.clone();
                for &(_, peer, end) in &changes[..=mid] {
                    next.insert(peer, end);
                }
                let bytes = snapshot(doc, &next)?;
                if bytes.len() <= limit || mid + 1 == changes.len() {
                    hi = mid;
                    candidate = Some(bytes);
                } else {
                    lo = mid + 1;
                }
            }
        }
    }
    let Some(bytes) = candidate else {
        return Ok(None);
    };
    let lean = LoroDoc::new();
    lean.import(&bytes)?;
    if !safe.includes_vv(&lean.shallow_since_vv().to_vv())
        || lean.oplog_vv() != doc.oplog_vv()
        || lean.get_deep_value_with_id() != doc.get_deep_value_with_id()
    {
        return Err(SyncError::Crdt(
            "compacted layer did not match its original".into(),
        ));
    }
    Ok(Some(lean))
}

fn pack(
    doc: &LoroDoc,
    lean: &LoroDoc,
    id: &SublayerId,
    history: &History,
    edits: &mut archive::Pack,
    stop: &AtomicBool,
) -> Result<(), SyncError> {
    let root = lean
        .try_frontiers_to_vv(&lean.shallow_since_frontiers())?
        .ok_or_else(|| SyncError::VersionNotAvailable(id.clone()))?;
    let old = doc.shallow_since_vv().to_vv();
    for checkpoint in history.checkpoints(&Line::Main) {
        if stop.load(Ordering::Acquire) {
            break;
        }
        let at = checkpoint.version.get(id);
        if !at.includes_vv(&root) && at.includes_vv(&old) {
            archive::save(doc, id, &at, edits)?;
        }
    }
    Ok(())
}

/// On the saving thread. A refused cut leaves the successful full save intact.
pub fn compact_file(path: &Path, now_seconds: i64) -> Result<bool, SyncError> {
    Ok(compact_for_limit(path, now_seconds, HUB_BASELINE)?.written)
}

/// A snapshot is one indivisible record. Leave room for framing and metadata.
pub const HUB_BASELINE: usize = 200 << 20;
pub fn folder_baseline() -> usize {
    crate::DirConfig::default().record_limit / 5 * 4
}

#[derive(Default)]
pub struct CompactResult {
    pub written: bool,
    pub too_large: bool,
}

pub fn compact_for_limit(
    path: &Path,
    now_seconds: i64,
    max: usize,
) -> Result<CompactResult, SyncError> {
    run(path, now_seconds, max, false, &AtomicBool::new(false))
}

/// While the project is still open, rewriting it has to pay for itself.
/// Closing bypasses both throttles and always checks the final saved state.
pub fn compact_on_save(
    path: &Path,
    now_seconds: i64,
    max: usize,
) -> Result<CompactResult, SyncError> {
    Cleanup::new(path).on_save(now_seconds, max)
}

impl Cleanup {
    pub fn on_save(&self, now_seconds: i64, max: usize) -> Result<CompactResult, SyncError> {
        let path = self.path.as_path();
        // A no-op scan leaves no timestamp in the package. Avoid loading it
        // again just to find out, including for a baseline above the limit.
        struct Check {
            path: std::path::PathBuf,
            max: usize,
            at: i64,
            too_large: bool,
        }
        static RECENT: std::sync::Mutex<Vec<Check>> = std::sync::Mutex::new(Vec::new());
        {
            let recent = RECENT.lock().unwrap();
            if let Some(c) = recent.iter().find(|c| {
                c.path == path
                    && c.max == max
                    && (0..1800).contains(&now_seconds.saturating_sub(c.at))
            }) {
                return Ok(CompactResult {
                    written: false,
                    too_large: c.too_large,
                });
            }
        }
        let result = run(path, now_seconds, max, true, &self.stop)?;
        if self.cancelled() {
            return Ok(result);
        }
        let mut recent = RECENT.lock().unwrap();
        recent.retain(|c| c.path != path || c.max != max);
        if recent.len() >= 64 {
            recent.remove(0);
        }
        recent.push(Check {
            path: path.to_owned(),
            max,
            at: now_seconds,
            too_large: result.too_large,
        });
        Ok(result)
    }
}

const LAST_CUT: &str = "checkpoints/last-cut";
fn run(
    path: &Path,
    now_seconds: i64,
    max: usize,
    interactive: bool,
    stop: &AtomicBool,
) -> Result<CompactResult, SyncError> {
    let mut result = CompactResult::default();
    if stop.load(Ordering::Acquire) {
        return Ok(result);
    }
    let file_error = |e| crate::dir::file_error(path, e);
    let Some(rewrite) = HistoryRewrite::begin(path) else {
        return Ok(result);
    };
    let mut docs = ProjectDocs::open(path).map_err(file_error)?;
    if interactive
        && let Some(bytes) = docs.read(LAST_CUT).map_err(file_error)?
        && let Ok(raw) = <[u8; 8]>::try_from(bytes)
        && (0..1800).contains(&now_seconds.saturating_sub(i64::from_le_bytes(raw)))
    {
        return Ok(result);
    }
    let history = History::load(path)?;
    let Some(seconds) = history.retention().and_then(|r| r.seconds()) else {
        return Ok(result);
    };
    let readers = history.readers();
    if !history.keep_original() {
        rewrite.expire_backup(&mut docs);
    }
    let mut edits = archive::Pack::new();
    for name in docs.names() {
        if stop.load(Ordering::Acquire) {
            return Ok(result);
        }
        let Some(DocKey::Sublayer(id)) = crate::document_of(&name) else {
            continue;
        };
        if docs.state_over_limit(&name, max).map_err(file_error)? {
            result.too_large = true;
            continue;
        }
        let Some(bytes) = docs.read(&name).map_err(file_error)? else {
            continue;
        };
        let doc = LoroDoc::new();
        doc.import(&bytes)?;
        let mut safe = doc.oplog_vv();
        for (_, _, known) in &readers {
            safe = safe.intersection(&known.get(&id));
        }
        // A live branch still uses its fork as the three-way merge base.
        for b in history.branches() {
            if b.from == Line::Main {
                safe = safe.intersection(&b.base.get(&id));
            }
        }
        if let Some(lean) = compact(
            &doc,
            &safe,
            now_seconds.saturating_sub(seconds),
            bytes.len(),
        )? {
            // Measure the exact message used for a first join. The root
            // can be much larger than today's state after a large deletion.
            let root = lean.shallow_since_frontiers();
            if lean.export(ExportMode::state_only(Some(&root)))?.len() > max {
                result.too_large = true;
                continue;
            }
            let slim = lean.export(ExportMode::Snapshot)?;
            if interactive {
                let savings = bytes.len().saturating_sub(slim.len());
                if savings < 4 << 20
                    && savings.saturating_mul(10) < doc.export(ExportMode::state_only(None))?.len()
                {
                    continue;
                }
            }
            pack(&doc, &lean, &id, &history, &mut edits, stop)?;
            if stop.load(Ordering::Acquire) {
                return Ok(result);
            }
            edits.insert(name, slim);
        }
    }
    if edits.is_empty() {
        return Ok(result);
    }
    edits.insert(LAST_CUT.into(), now_seconds.to_le_bytes().to_vec());
    let live = archive::live_entries(&history, &mut docs, &edits)?;
    drop(docs);
    result.written = rewrite
        .publish(edits, &live, history.keep_original(), stop)
        .map_err(file_error)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_fast_prerequisite_delays_the_dependent_slow_edit() {
        let a = LoroDoc::new();
        let b = LoroDoc::new();
        let now = 2_000_000_000;
        a.set_next_commit_timestamp(now - 36 * 3600);
        a.get_map("m").insert("prefix", 1).unwrap();
        a.commit();
        let prefix = a.oplog_vv();
        a.set_next_commit_timestamp(now + 3 * 3600);
        a.get_map("m").insert("fast", 2).unwrap();
        a.commit();
        b.import(&a.export(ExportMode::Snapshot).unwrap()).unwrap();
        b.set_next_commit_timestamp(now - 86400);
        b.get_map("m").insert("slow", 3).unwrap();
        b.commit();
        // Modern Loro normally clamps the second clock. Exercise a legacy
        // timestamp selection explicitly as well.
        let mut skewed = b.oplog_vv();
        for (&peer, &end) in prefix.iter() {
            skewed.insert(peer, end);
        }
        assert_eq!(close_floor(&b, &b.oplog_vv(), skewed).unwrap(), prefix);
        let cut = boundary(&b, &b.oplog_vv(), now - 3600).unwrap();
        assert_eq!(cut, prefix);
        snapshot(&b, &cut).unwrap();
        assert_eq!(
            boundary(&b, &b.oplog_vv(), now + 4 * 3600).unwrap(),
            b.oplog_vv()
        );
    }
}
