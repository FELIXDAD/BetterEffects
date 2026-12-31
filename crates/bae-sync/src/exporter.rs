//! At most one encoded frame in preparation per interactive session.
//! The worker has no transport and never advances the remote version.
use crate::{DocKey, Message, SyncError, batches::Batches};
use bae_model::loro::{JsonMapOp, JsonOpContent, LoroDoc, LoroValue, VersionVector};
use std::{
    sync::{Arc, mpsc},
    task::Poll,
};

pub(crate) type Wake = Arc<dyn Fn() + Send + Sync>;

type Part = (Batches, Result<Message, SyncError>);

struct Pending {
    key: DocKey,
    base: VersionVector,
    end: VersionVector,
    ready: mpsc::Receiver<Part>,
}

#[derive(Default)]
pub(crate) struct Exporter {
    wake: Option<Wake>,
    pending: Option<Pending>,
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
            let valid = local.includes_vv(&p.end) && known.intersection(&p.end) == p.base;
            self.pending = None;
            if valid && result.is_some() {
                return Poll::Ready(result);
            }
        }
        if plan.is_none() && !large(source, known, local) {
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
            key: key.clone(),
            base: known.intersection(local),
            end: local.clone(),
            ready,
        });
        Poll::Pending
    }
}

// Most drags touch just one small scalar. Bound the work on the caller even
// for a large paste. Loro shares strings and binary values on clone.
fn large(doc: &LoroDoc, known: &VersionVector, local: &VersionVector) -> bool {
    let spans = known.get_missing_span(local);
    if spans
        .iter()
        .map(|s| (s.counter.end - s.counter.start) as usize)
        .sum::<usize>()
        >= 64
    {
        return true;
    }
    let mut bytes = 0usize;
    for span in spans {
        for change in doc.export_json_in_id_span(span) {
            for op in change.ops {
                if let JsonOpContent::Map(JsonMapOp::Insert { value, .. }) = op.content {
                    bytes += match value {
                        LoroValue::String(s) => s.len(),
                        LoroValue::Binary(b) => b.len(),
                        _ => 0,
                    };
                    if bytes >= 4 << 20 {
                        return true;
                    }
                }
            }
        }
    }
    false
}
