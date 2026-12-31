//! Splitting *operations*, never bytes. Each prefix must be usable by an old
//! reader on its own: a later frame can be lost, delayed or never written.
use bae_model::loro::{
    Counter, ExportMode, ID, IdSpan, LoroDoc, LoroValue, TreeParentId, ValueOrContainer,
    VersionVector,
};

use crate::{
    DocKey, Message, SyncError,
    ops::{Target, Walker},
};

/// Only remember split points across backpressure, not the encoded document.
/// Each pending interval is (from, last end], followed by the other ends in
/// reverse order. A changed peer version invalidates the plan.
#[derive(Debug)]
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
            // When every author has one operation left, take just the first.
            let pivot = if width(longest) == 1 {
                let mut first = clock(longest, longest.counter.start)?;
                for s in &spans {
                    first = first.min(clock(s, s.counter.start)?);
                }
                first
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
    pub fn next(
        &mut self,
        source: &LoroDoc,
        doc: &DocKey,
        limit: usize,
    ) -> Result<Message, SyncError> {
        loop {
            let end = self.ends.last().expect("pending range");
            let spans = self.from.get_missing_span(end);
            let data = source.export(ExportMode::updates_in_range(spans))?;
            let msg = Message::Updates {
                doc: doc.clone(),
                version: end.clone(),
                data,
            };
            if let Err(e) = crate::transport::check_size(&msg, Some(limit)) {
                drop(msg);
                if self.bisect(source)? {
                    continue;
                }
                return Err(e);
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
