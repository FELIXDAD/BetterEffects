//! The people editing a shared project with us, as panels show them: name and
//! color, what they selected and have open, where their playhead is, which
//! property they are editing, which panel is in front. The shell fills
//! [`Collaborators`] (an app resource) from the shared folder's presence;
//! panels read it to mark other people's work in their color. Nothing here
//! blocks anyone: edits meet in the document (CRDT), the marks are hints.

use std::sync::{Arc, RwLock};

use bae_model::{AuthorId, PrimPath, Time};
use egui::Color32;

/// Another person on the shared project.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Collaborator {
    /// Stable while they stay connected (their client ID).
    pub id: String,
    pub name: String,
    /// Who they are in the project's history (their edits' author), when
    /// they say ([`crate::history::AuthorNames`]).
    pub author: Option<AuthorId>,
    pub color: Color32,
    pub selection: Vec<PrimPath>,
    /// Comps open in their viewer and Timeline.
    pub open: Vec<PrimPath>,
    /// Their current comp and time.
    pub playhead: Option<(PrimPath, Time)>,
    /// The property they are editing (prim, attribute).
    pub property: Option<(PrimPath, String)>,
    /// The panel in front (panel kind).
    pub panel: Option<String>,
    /// The properties they are changing right now (prim, attribute): a drag
    /// or typing in progress, or a change a few seconds ago.
    pub editing: Vec<(PrimPath, String)>,
    /// The branch they work on when it is not the line edited here: where
    /// they are means nothing here, so nothing of it is set or shown.
    pub elsewhere: Option<String>,
}

impl Collaborator {
    /// They selected `path`.
    pub fn selects(&self, path: &PrimPath) -> bool {
        self.selection.contains(path)
    }

    /// They are editing attribute `attr` of `path`.
    pub fn edits(&self, path: &PrimPath, attr: &str) -> bool {
        self.property
            .as_ref()
            .is_some_and(|(p, a)| p == path && a == attr)
    }

    /// They are changing attribute `attr` of `path` right now.
    pub fn changing(&self, path: &PrimPath, attr: &str) -> bool {
        self.editing.iter().any(|(p, a)| p == path && a == attr)
    }

    /// They are changing a property of `prim` or of something inside it.
    pub fn changing_in(&self, prim: &PrimPath) -> bool {
        self.editing.iter().any(|(p, _)| prim.is_prefix_of(p))
    }
}

/// Everyone else on the shared project and whom the local user follows (an
/// app resource; empty while the project is not shared).
#[derive(Clone, Default)]
pub struct Collaborators(Arc<RwLock<State>>);

#[derive(Default)]
struct State {
    list: Arc<[Collaborator]>,
    following: Option<String>,
}

impl Collaborators {
    pub fn get(&self) -> Arc<[Collaborator]> {
        self.0.read().unwrap().list.clone()
    }

    /// Replaces the list; whom we follow is forgotten once they left.
    pub fn set(&self, list: Vec<Collaborator>) {
        let mut state = self.0.write().unwrap();
        if let Some(id) = &state.following
            && !list.iter().any(|c| c.id == *id)
        {
            state.following = None;
        }
        state.list = Arc::from(list);
    }

    /// The collaborator whose comp and time the local view follows.
    pub fn following(&self) -> Option<String> {
        self.0.read().unwrap().following.clone()
    }

    pub fn follow(&self, id: Option<String>) {
        self.0.write().unwrap().following = id;
    }
}

/// Incoming content for one layer. The transport adapter combines batches
/// per layer and counts shared bytes only once across the manifest.
#[derive(Clone, Debug)]
pub struct LayerTransfer {
    pub layer: PrimPath,
    /// None means that neither a fraction nor an ETA can be shown yet.
    pub total_bytes: Option<u64>,
    pub received_bytes: u64,
    /// Estimated by the transport, including queued work.
    pub eta_seconds: Option<u64>,
    /// Only true when there is no usable local content for this layer.
    pub whole_layer: bool,
}

impl LayerTransfer {
    pub fn fraction(&self) -> Option<f32> {
        self.total_bytes
            .filter(|&n| n > 0)
            .map(|n| self.received_bytes.min(n) as f32 / n as f32)
    }

    /// The hover explanation, or the shorter notice on a missing layer.
    pub fn message(&self, clicked: bool) -> String {
        use crate::tr;
        match (clicked, self.total_bytes.and(self.eta_seconds)) {
            (false, Some(s)) => {
                tr("A collaborator changed this layer, {s} s left").replace("{s}", &s.to_string())
            }
            (true, Some(s)) => tr("Syncing, {s} s left").replace("{s}", &s.to_string()),
            (false, None) => tr("Syncing a collaborator's changes to this layer").to_owned(),
            (true, None) => tr("Syncing layer").to_owned(),
        }
    }
}

/// One consistent read for the timeline and the window's progress notice.
#[derive(Debug)]
pub struct TransferBatch {
    pub layers: std::collections::BTreeMap<PrimPath, LayerTransfer>,
    bytes: Option<(u64, u64)>,
    eta: Option<u64>,
}

impl TransferBatch {
    pub fn fraction(&self) -> Option<f32> {
        self.bytes.map(|(done, total)| done as f32 / total as f32)
    }

    pub fn status(&self) -> String {
        use crate::tr;
        let Some((done, total)) = self.bytes else {
            return tr("Syncing layers").to_owned();
        };
        let left = total - done;
        let size = if left >= 1_000_000 {
            format!("{:.1} MB", left as f64 / 1e6)
        } else if left >= 1000 {
            format!("{} KB", left.div_ceil(1000))
        } else {
            format!("{left} B")
        };
        match self.eta {
            Some(s) => tr("Syncing, {size} left, {s} s").replace("{s}", &s.to_string()),
            None => tr("Syncing, {size} left").to_owned(),
        }
        .replace("{size}", &size)
    }
}

/// The adapter publishes a replacement on a progress tick and clears it
/// on completion, disconnect or project change. No project data is held.
#[derive(Clone, Default)]
pub struct LayerTransfers(Arc<RwLock<Option<Arc<TransferBatch>>>>);

impl LayerTransfers {
    pub fn get(&self) -> Option<Arc<TransferBatch>> {
        self.0.read().unwrap().clone()
    }

    pub fn set(&self, updates: Vec<LayerTransfer>) {
        let layers: std::collections::BTreeMap<_, _> = updates
            .into_iter()
            .filter(|t| t.total_bytes.is_none_or(|n| t.received_bytes < n))
            .map(|t| (t.layer.clone(), t))
            .collect();
        let batch = (!layers.is_empty()).then(|| {
            let bytes = layers.values().try_fold((0u64, 0u64), |(done, total), t| {
                Some((
                    done.checked_add(t.received_bytes)?,
                    total.checked_add(t.total_bytes?)?,
                ))
            });
            let eta = layers
                .values()
                .try_fold(0, |s, t| Some(s.max(t.eta_seconds?)));
            Arc::new(TransferBatch { layers, bytes, eta })
        });
        *self.0.write().unwrap() = batch;
    }
}

#[cfg(test)]
mod transfer_tests {
    use super::*;

    #[test]
    fn totals_are_byte_weighted_and_unknown_sizes_hide_estimates() {
        let pending = LayerTransfers::default();
        let item = |name: &str, total_bytes, received_bytes, eta_seconds| LayerTransfer {
            layer: PrimPath::new(name).unwrap(),
            total_bytes,
            received_bytes,
            eta_seconds,
            whole_layer: false,
        };
        pending.set(vec![
            item("/a", Some(100), 90, Some(1)),
            item("/b", Some(900), 110, Some(8)),
        ]);
        let batch = pending.get().unwrap();
        assert_eq!(batch.fraction(), Some(0.2));
        assert_eq!(batch.eta, Some(8));
        assert!(batch.status().contains("800 B"));
        let unknown = item("/b", None, 110, Some(8));
        assert!(!unknown.message(false).contains('8'));
        pending.set(vec![unknown]);
        assert_eq!(pending.get().unwrap().fraction(), None);
        pending.set(vec![item("/a", Some(100), 101, None)]);
        assert!(pending.get().is_none());
        pending.set(vec![item("/a", None, 0, None)]);
        pending.set(vec![]);
        assert!(pending.get().is_none());
    }
}
