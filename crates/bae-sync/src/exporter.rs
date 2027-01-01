//! At most one encoded frame in preparation per interactive session.
//! The worker has no transport and never advances the remote version.
use crate::{DocKey, Message, SyncError, batches::Batches};
use bae_model::loro::{LoroDoc, VersionVector};
use std::{
    sync::{Arc, Weak, mpsc},
    task::Poll,
};

pub(crate) type Wake = Arc<dyn Fn() + Send + Sync>;

type Part = (Batches, Result<Message, SyncError>);

// Do not retain a replaced project just to identify a warm document.
type Identity = Weak<dyn Send + Sync>;

fn identity(doc: &LoroDoc) -> Identity {
    let log: Arc<dyn Send + Sync> = doc.inner().oplog().clone();
    Arc::downgrade(&log)
}

struct Pending {
    source: Identity,
    key: DocKey,
    base: VersionVector,
    end: VersionVector,
    ready: mpsc::Receiver<Part>,
}

#[derive(Default)]
pub(crate) struct Exporter {
    wake: Option<Wake>,
    pending: Option<Pending>,
    warm: Option<Identity>,
}

impl std::fmt::Debug for Exporter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Exporter")
            .field("pending", &self.key())
            .finish()
    }
}

impl Exporter {
    pub fn enable(&mut self, wake: Wake) {
        self.wake = Some(wake);
    }

    pub fn enabled(&self) -> bool {
        self.wake.is_some()
    }

    pub fn key(&self) -> Option<&DocKey> {
        self.pending.as_ref().map(|p| &p.key)
    }

    pub fn clear(&mut self) {
        self.pending = None;
        self.warm = None;
    }

    /// None keeps the usual inline path. Pending means we will be woken,
    /// even if another document is currently occupying the worker slot.
    pub fn poll(
        &mut self,
        source: &LoroDoc,
        key: &DocKey,
        (known, local): (&VersionVector, &VersionVector),
        plan: Option<&Batches>,
        limit: usize,
    ) -> Poll<Option<Part>> {
        let Some(wake) = &self.wake else {
            return Poll::Ready(None);
        };
        let id = identity(source);
        if let Some(p) = &self.pending
            && &p.key == key
        {
            let result = match p.ready.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Empty) => return Poll::Pending,
                Err(mpsc::TryRecvError::Disconnected) => None,
            };
            // Edits during export are fine. A replaced document or a Hello
            // that revoked one of the dependencies requires a fresh plan.
            let valid = id.ptr_eq(&p.source)
                && local.includes_vv(&p.end)
                && known.intersection(&p.end) == p.base;
            self.pending = None;
            if valid && result.is_some() {
                self.warm = Some(id);
                return Poll::Ready(result);
            }
        }
        // The first export, a cold block, or an uncertain size always goes
        // to the worker. Even a one-op estimate can scan a large backing store.
        if plan.is_none()
            && self.warm.as_ref().is_some_and(|last| id.ptr_eq(last))
            && hot_edit(source, known, local)
        {
            return Poll::Ready(None);
        }
        if self.pending.is_some() {
            return Poll::Pending;
        }
        let mut job = plan.cloned().unwrap_or_else(|| Batches::new(known, local));
        let (tx, ready) = mpsc::channel();
        let wake = wake.clone();
        let doc = source.clone();
        let name = key.clone();
        if std::thread::Builder::new()
            .name("bae-sync-export".into())
            .spawn(move || {
                let msg = job.next(&doc, &name, limit);
                if tx.send((job, msg)).is_ok() {
                    wake();
                }
            })
            .is_err()
        {
            return Poll::Ready(None);
        }
        self.pending = Some(Pending {
            source: id,
            key: key.clone(),
            base: known.intersection(local),
            end: local.clone(),
            ready,
        });
        Poll::Pending
    }
}

fn hot_edit(doc: &LoroDoc, known: &VersionVector, local: &VersionVector) -> bool {
    let spans = known.get_missing_span(local);
    let [span] = spans.as_slice() else {
        return false;
    };
    span.peer == doc.peer_id()
        && span.counter.end - span.counter.start < 64
        && doc
            .inner()
            .oplog()
            .lock()
            .change_store()
            .is_cached_scalar_edit(*span)
}
