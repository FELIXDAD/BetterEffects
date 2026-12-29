//! A file's layers that were read to be chosen from: who shows them next gets them and does
//! not read the file again.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use crate::Layers;

/// A file's size and modification time in milliseconds.
pub(crate) type Stamp = Option<(u64, Option<u64>)>;

pub(crate) fn stamp(file: &Path) -> Stamp {
    let meta = std::fs::metadata(file).ok()?;
    let modified = meta.modified().ok();
    let modified = modified.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    Some((meta.len(), modified.map(|d| d.as_millis() as u64)))
}

type Kept = Option<(PathBuf, Stamp, Arc<Layers>)>;

static KEPT: Mutex<Kept> = Mutex::new(None);

/// Keeps `layers`, those of the first page of `file` as it is now, for whoever draws them
/// first; one file at a time.
pub fn keep_layers(file: &Path, layers: Arc<Layers>) {
    let kept = Some((file.to_owned(), stamp(file), layers));
    *KEPT.lock().unwrap_or_else(PoisonError::into_inner) = kept;
}

/// The layers kept of `file`, if it is still as it was.
#[cfg(feature = "render")]
pub(crate) fn take(file: &Path) -> Option<Arc<Layers>> {
    let now = stamp(file);
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    let (.., layers) = kept.take_if(|kept| kept.0 == *file && kept.1 == now)?;
    Some(layers)
}
