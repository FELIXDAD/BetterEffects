//! Splitting *operations*, never bytes. Each prefix must be usable by an old
//! reader on its own: a later frame can be lost, delayed or never written.
use bae_model::loro::{
    Counter, ID, IdSpan, LoroDoc, LoroValue, TreeParentId, ValueOrContainer, VersionVector,
};

use crate::{
    DocKey, Message, SyncError,
    ops::{Target, Walker},
};

const TARGET: usize = 8 << 20;
type Clock = (u64, u64);

fn clock(source: &LoroDoc, s: &IdSpan, at: Counter) -> Result<Clock, SyncError> {
    operation_clock(source, s, at, "missing operation while splitting an update")
}

fn operation_clock(
    source: &LoroDoc,
    s: &IdSpan,
    at: Counter,
    missing: &'static str,
) -> Result<Clock, SyncError> {
    let change = source
        .try_get_change(ID::new(s.peer, at))?
        .ok_or_else(|| SyncError::Crdt(missing.into()))?;
    Ok((
        u64::from(change.lamport) + (at - change.id.counter) as u64,
        s.peer,
    ))
}

pub(crate) enum Prefix {
    Before(Clock),
    Through(Clock),
    WholeChangesBefore(Clock),
}

/// The total order (Lamport, peer) extends the causal order. A block can
/// contain operations on both sides of a dependency on another peer.
pub(crate) fn truncate_at(
    source: &LoroDoc,
    from: &VersionVector,
    end: &mut VersionVector,
    prefix: Prefix,
) -> Result<(), SyncError> {
    let whole = matches!(prefix, Prefix::WholeChangesBefore(_));
    let missing = if whole {
        "missing history prefix"
    } else {
        "missing operation while splitting an update"
    };
    for s in from.get_missing_span(end) {
        let (mut l, mut r) = (s.counter.start, s.counter.end);
        while l < r {
            let at = l + (r - l) / 2;
            let time = operation_clock(source, &s, at, missing)?;
            let keep = match prefix {
                Prefix::Before(pivot) | Prefix::WholeChangesBefore(pivot) => time < pivot,
                Prefix::Through(pivot) => time <= pivot,
            };
            if keep {
                l = at + 1;
            } else {
                r = at;
            }
        }
        // History cuts preserve whole transactions, including at a shallow root.
        if whole
            && l < s.counter.end
            && let Some(c) = source.try_get_change(ID::new(s.peer, l))?
        {
            l = c.id.counter.max(s.counter.start);
        }
        if l > 0 {
            end.insert(s.peer, l);
        } else {
            end.remove(&s.peer);
        }
    }
    Ok(())
}

/// Consider one block per author at a time. Stop before encoding the first
/// block that would overflow the budget. No encoding or whole-history scan.
fn prefix(
    source: &LoroDoc,
    from: &VersionVector,
    end: &VersionVector,
    budget: usize,
) -> Result<Option<VersionVector>, SyncError> {
    use std::{cmp::Reverse, collections::BinaryHeap};
    let mut spans = from.get_missing_span(end);
    let multiple = spans.len() > 1;
    let first = |s: &IdSpan| {
        if multiple {
            clock(source, s, s.counter.start)
        } else {
            Ok((0, s.peer))
        }
    };
    let mut queue = BinaryHeap::new();
    for (i, s) in spans.iter().enumerate() {
        queue.push(Reverse((first(s)?, i)));
    }
    let store = source.inner().oplog().lock().change_store().clone();
    let mut selected = from.clone();
    let mut left = budget;
    while let Some(Reverse((at, i))) = queue.pop() {
        let s = &mut spans[i];
        let (next, bytes) = store
            .update_block_hint(ID::new(s.peer, s.counter.start), s.counter.end, left, true)
            .ok_or_else(|| {
                SyncError::Crdt("missing operation block while splitting an update".into())
            })?;
        if bytes > left && left < budget {
            // Accepted blocks may straddle the earliest excluded operation.
            if multiple {
                truncate_at(source, from, &mut selected, Prefix::Before(at))?;
            }
            return Ok(Some(selected));
        }
        // Always try at least one block. An indivisible operation can be
        // larger than the target but still fit the transport.
        left = left.saturating_sub(bytes);
        s.counter.start = next.min(s.counter.end);
        selected.insert(s.peer, s.counter.start);
        if s.counter.start < s.counter.end {
            queue.push(Reverse((first(s)?, i)));
        }
    }
    Ok(None)
}

/// The folder can rebuild missing records straight from the live store.
/// Include in-memory map values. A shallow base still needs a snapshot.
pub(crate) fn exceeds(source: &LoroDoc, spans: &[IdSpan], budget: usize) -> bool {
    let store = source.inner().oplog().lock().change_store().clone();
    let mut left = budget;
    for s in spans {
        let mut at = s.counter.start;
        while at < s.counter.end {
            let Some((next, size)) =
                store.update_block_hint(ID::new(s.peer, at), s.counter.end, left, false)
            else {
                return true;
            };
            let Some(rest) = left.checked_sub(size) else {
                return true;
            };
            left = rest;
            at = next;
        }
    }
    false
}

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

    /// The estimate was too low. Cut the longest counter range in
    /// half. The total order (Lamport, peer) extends the causal order, so
    /// each author's lower bound at this cut yields a closed version, even
    /// when a change depends on an operation inside another author's change.
    fn bisect(&mut self, source: &LoroDoc) -> Result<bool, SyncError> {
        let end = self.ends.last().expect("pending range");
        let spans = self.from.get_missing_span(end);
        let width = |s: &IdSpan| s.counter.end - s.counter.start;
        let Some(longest) = spans.iter().max_by_key(|s| width(s)) else {
            return Ok(false);
        };
        let mut mid = self.from.clone();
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
                    .map(|s| clock(source, s, s.counter.start))
                    .collect::<Result<Vec<_>, _>>()?;
                *times.select_nth_unstable(spans.len() / 2 - 1).1
            } else {
                clock(
                    source,
                    longest,
                    longest.counter.start + width(longest) / 2 - 1,
                )?
            };
            mid = end.clone();
            truncate_at(source, &self.from, &mut mid, Prefix::Through(pivot))?;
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
        let target = TARGET.min(limit);
        if let Some(mid) = prefix(
            source,
            &self.from,
            self.ends.last().expect("pending range"),
            target.max(4096),
        )? {
            self.ends.push(mid);
        }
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
            if msg.encoded_len() > target {
                if self.bisect(source)? {
                    continue;
                }
                if msg.encoded_len() > limit {
                    return Ok(msg);
                }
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
        Walker::new(source).walk_report(span, &mut |op| {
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
                        bae_model::Value::from_stored_json(&text(name.get("value"))?)?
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
