//! AE's opaque LRdr may contain absolute output paths. The original lives
//! in this user's state directory. Even a full Loro snapshot is safe to
//! share. The optional manifest field is only a content address.

use super::{ProjectError, ProjectManifest, write_atomic};
use crate::Bytes;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, OnceLock, Weak};

const KEY: &str = "local_ae_queue";

#[derive(Debug)]
pub(crate) struct Source {
    pub(crate) bytes: Bytes,
    // Computed at most once, on the saving thread.
    address: OnceLock<String>,
}

pub(crate) type LocalQueue = Arc<Source>;

// Without a configured local profile, a library host can share the source
// between live documents only. Don't retain a closed project's module data.
static MEMORY: LazyLock<Mutex<HashMap<String, Weak<Source>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub(crate) fn new(bytes: Bytes) -> LocalQueue {
    Arc::new(Source {
        bytes,
        address: OnceLock::new(),
    })
}

pub(super) fn save(
    manifest: &mut ProjectManifest,
    queue: Option<&LocalQueue>,
) -> Result<(), ProjectError> {
    let Some(queue) = queue else {
        // A different computer may save it back. Retain the owner's key.
        return Ok(());
    };
    let id = queue
        .address
        .get_or_init(|| blake3::hash(&queue.bytes).to_hex().to_string());
    if let Some(dir) = crate::asset::state_dir() {
        let path = dir.join("ae-queues").join(id);
        if !path.is_file() {
            write_atomic(&path, &queue.bytes)?;
        }
    } else {
        let mut live = MEMORY.lock().unwrap();
        live.retain(|_, entry| entry.strong_count() > 0);
        live.insert(id.clone(), Arc::downgrade(queue));
    }
    manifest.extra.insert(KEY.into(), id.clone().into());
    Ok(())
}

pub(super) fn read(manifest: &ProjectManifest) -> Option<LocalQueue> {
    let id = manifest.extra.get(KEY)?.as_str()?;
    // Only canonical content addresses. A project does not choose a path.
    let hash = blake3::Hash::from_hex(id).ok()?;
    if hash.to_hex().as_str() != id {
        return None;
    }
    let Some(dir) = crate::asset::state_dir() else {
        return MEMORY.lock().unwrap().get(id)?.upgrade();
    };
    let file = dir.join("ae-queues").join(id);
    let bytes = std::fs::read(file).ok()?;
    (blake3::hash(&bytes) == hash).then(|| {
        Arc::new(Source {
            bytes: bytes.into(),
            address: OnceLock::from(id.to_owned()),
        })
    })
}
