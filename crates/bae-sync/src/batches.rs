//! Splitting *operations*, never bytes. Each prefix must be usable by an old
//! reader on its own: a later frame can be lost, delayed or never written.
use bae_model::loro::{
    Counter, ID, IdSpan, LoroDoc, LoroValue, TreeParentId, ValueOrContainer, VersionVector,
};

use crate::{
    DocKey, Message, SyncError,
    ops::{Target, Walker},
};

/// Only remember split points across backpressure, not the encoded document.
/// Each pending interval is (from, last end], followed by the other ends in
/// reverse order. A changed peer version invalidates the plan.
#[derive(Clone, Debug)]
pub(crate) struct Batches {
    from: VersionVector,
    ends: Vec<VersionVector>,
}

impl Batches {
    pub fn new(from: &VersionVector, to: &VersionVector) -> Self {
        Self {
            from: from.intersection(to),
            ends: vec![to.clone()],
        }
    }

    pub fn resumes(&self, known: &VersionVector, local: &VersionVector) -> bool {
        self.ends
            .first()
            .is_some_and(|end| local.includes_vv(end) && known.intersection(end) == self.from)
    }

    pub fn reached(&self) -> &VersionVector {
        &self.from
    }

    pub fn pending(&self) -> bool {
        !self.ends.is_empty()
    }

    /// The original export was too big. Cut the longest counter range in
    /// half. The total order (Lamport, peer) extends the causal order, so
    /// each author's lower bound at this cut yields a closed version, even
    /// when a change depends on an operation inside another author's change.
    pub fn bisect(&mut self, source: &LoroDoc) -> Result<bool, SyncError> {
        let end = self.ends.last().expect("pending range");
        let spans = self.from.get_missing_span(end);
        let width = |s: &IdSpan| s.counter.end - s.counter.start;
        let Some(longest) = spans.iter().max_by_key(|s| width(s)) else {
            return Ok(false);
        };
        let mut mid = self.from.clone();
        let clock = |s: &IdSpan, at: Counter| {
            let change = source.try_get_change(ID::new(s.peer, at))?.ok_or_else(|| {
                SyncError::Crdt("missing operation while splitting an update".into())
            })?;
            Ok::<_, SyncError>((
                u64::from(change.lamport) + (at - change.id.counter) as u64,
                s.peer,
            ))
        };
        if spans.len() == 1 {
            if width(longest) == 1 {
                return Ok(false);
            }
            mid.insert(longest.peer, longest.counter.start + width(longest) / 2);
        } else {
            // If every author has just one operation, bisect the authors.
            let pivot = if width(longest) == 1 {
                let mut times = spans
                    .iter()
                    .map(|s| clock(s, s.counter.start))
                    .collect::<Result<Vec<_>, _>>()?;
                *times.select_nth_unstable(spans.len() / 2 - 1).1
            } else {
                clock(longest, longest.counter.start + width(longest) / 2 - 1)?
            };
            for s in &spans {
                let (mut l, mut r) = (s.counter.start, s.counter.end);
                while l < r {
                    let at = l + (r - l) / 2;
                    if clock(s, at)? <= pivot {
                        l = at + 1;
                    } else {
                        r = at;
                    }
                }
                if l > s.counter.start {
                    mid.insert(s.peer, l);
                }
            }
        }
        self.ends.push(mid);
        Ok(true)
    }

    /// Encode exact ranges rather than exporting all edits since a version.
    /// Include the doc key and the *actual* version vector in the size check.
    /// A single operation over the limit is returned without advancing.
    /// The caller checks it before writing and reports the refused record.
    pub fn next(
        &mut self,
        source: &LoroDoc,
        doc: &DocKey,
        limit: usize,
    ) -> Result<Message, SyncError> {
        loop {
            let end = self.ends.last().expect("pending range");
            let spans = self.from.get_missing_span(end);
            // Pin the store, not the document lock. Ranges refer only to
            // committed operations, including when a new edit is in progress.
            let store = source.inner().oplog().lock().change_store().clone();
            let data = store.export_ranges_aside(&spans)?;
            let msg = Message::Updates {
                doc: doc.clone(),
                version: end.clone(),
                data,
            };
            if crate::transport::check_size(&msg, Some(limit)).is_err() {
                if self.bisect(source)? {
                    continue;
                }
                return Ok(msg);
            }
            // A failed range read in the change store can yield an empty
            // stream. Never advance past operations the frame did not carry.
            if let Message::Updates { data, .. } = &msg {
                let meta = LoroDoc::decode_import_blob_meta(data, true)?;
                if !covers(&spans, &meta.partial_start_vv, &meta.partial_end_vv) {
                    return Err(SyncError::Crdt("incomplete range export".into()));
                }
            }
            self.from = self.ends.pop().expect("pending range");
            return Ok(msg);
        }
    }

    /// Only resolve the one operation which did not fit. Never put its
    /// (possibly very large and private) value in the status.
    pub fn edit(&self, source: &LoroDoc) -> Option<String> {
        let span = *self.from.get_missing_span(self.ends.last()?).first()?;
        let mut label = None;
        Walker::new(source).walk(span, |op| {
            let Some(tree) = source.try_get_tree("prims") else {
                return;
            };
            let mut node = op.target.node();
            let attr = match op.target {
                Target::Element { attr, .. } => Some(attr),
                _ => op.key.map(|(_, k)| k),
            };
            let text = |value| match value {
                Some(ValueOrContainer::Value(LoroValue::String(s))) => Some(s.to_string()),
                _ => None,
            };
            let mut names = Vec::new();
            for _ in 0..64 {
                let Ok(meta) = tree.get_meta(node) else { break };
                let title = || {
                    use bae_model::loro::Container::Map;
                    let ValueOrContainer::Container(Map(attrs)) = meta.get("attrs")? else {
                        return None;
                    };
                    let ValueOrContainer::Container(Map(name)) = attrs.get("name")? else {
                        return None;
                    };
                    let bae_model::Value::String(s) =
                        serde_json::from_str(&text(name.get("value"))?).ok()?
                    else {
                        return None;
                    };
                    (!s.is_empty()).then_some(s)
                };
                if let Some(name) = title().or_else(|| text(meta.get("name"))) {
                    names.push(name);
                }
                if text(meta.get("type")).as_deref() == Some("Layer") {
                    break;
                }
                let Some(TreeParentId::Node(parent)) = tree.parent(node) else {
                    break;
                };
                node = parent;
            }
            names.reverse();
            if let Some(attr) = attr {
                names.push(attr.into());
            }
            if !names.is_empty() {
                label = Some(names.join(" / "));
            }
        });
        label
    }
}

fn covers(spans: &[IdSpan], start: &VersionVector, end: &VersionVector) -> bool {
    spans.iter().all(|s| {
        start.get(&s.peer).copied().unwrap_or(0) <= s.counter.start
            && end.get(&s.peer).is_some_and(|&n| n >= s.counter.end)
    })
}

// A wider block can carry an extra author and operations on both sides.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_gap_in_the_requested_ranges_blocks_progress() {
        let spans = [IdSpan::new(1, 3, 10), IdSpan::new(2, 0, 7)];
        let mut start = VersionVector::new();
        let mut end = VersionVector::new();
        start.insert(1, 1);
        end.insert(1, 11);
        end.insert(2, 7);
        end.insert(3, 1);
        assert!(covers(&spans, &start, &end));
        start.insert(1, 4);
        assert!(!covers(&spans, &start, &end));
        start.insert(1, 3);
        end.insert(1, 9);
        assert!(!covers(&spans, &start, &end));
        end.insert(1, 10);
        end.remove(&2);
        assert!(!covers(&spans, &start, &end));
    }
}
