//! Checkpoints older than the retained log. Each sublayer has an independent
//! state, including the original tree IDs used by diff and revert. Only the
//! scratch document is edited, never the active stage or a synchronized log.
use crate::SyncError;
use bae_model::{
    ColdSort as _, Sublayer, SublayerId, Value,
    loro::{ExportMode, LoroDoc, TreeID, VersionVector},
    project::ProjectDocs,
};
use serde::{Deserialize, Serialize};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

#[derive(Serialize, Deserialize)]
struct Entry {
    snapshot: String,
    states: Vec<Field>,
}
#[derive(Serialize, Deserialize)]
struct Field {
    peer: u64,
    counter: i32,
    attr: String,
    binary: bool,
    parts: Vec<String>,
}
pub(super) type Pack = BTreeMap<String, Vec<u8>>;
fn digest(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}
fn name(id: &SublayerId, vv: &VersionVector) -> String {
    // The digest includes the JSON object in numeric peer order. Sort the
    // references directly instead of building a tree just to iterate it.
    struct Peers<'a>(&'a VersionVector);
    impl Serialize for Peers<'_> {
        fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            let mut peers: Vec<_> = self.0.iter().collect();
            if peers.len() > 1 {
                peers.cold_sort();
            }
            serializer.collect_map(peers)
        }
    }
    let hash = digest(&serde_json::to_vec(&(id, Peers(vv))).expect("version"));
    format!("checkpoints/nodes/{hash}")
}

fn put(out: &mut Pack, bytes: &[u8]) -> String {
    let hash = digest(bytes);
    out.entry(format!("checkpoints/data/{hash}"))
        .or_insert_with(|| bytes.to_vec());
    hash
}

// A gear hash forgets a changed byte after 64 shifts. Cut on content so
// insertion near the beginning does not replace every later block.
fn blocks(mut bytes: &[u8], out: &mut Pack) -> Vec<String> {
    let mut list = Vec::new();
    while !bytes.is_empty() {
        let mut size = bytes.len().min(256 * 1024);
        let mut h = 0_u64;
        for (i, &byte) in bytes[..size].iter().enumerate().skip(16 * 1024 - 64) {
            let x = (u64::from(byte) + 1).wrapping_mul(0x9e3779b97f4a7c15);
            h = h.wrapping_mul(2).wrapping_add(x ^ (x >> 29));
            if i + 1 >= 16 * 1024 && h & 0xffff == 0 {
                size = i + 1;
                break;
            }
        }
        list.push(put(out, &bytes[..size]));
        bytes = &bytes[size..];
    }
    list
}

fn state(doc: &LoroDoc, field: &Field, raw: Option<Vec<u8>>) -> Result<(), SyncError> {
    let meta = doc
        .get_tree("prims")
        .get_meta(TreeID::new(field.peer, field.counter))?;
    let prop = meta
        .ensure_mergeable_map("attrs")?
        .ensure_mergeable_map(&field.attr)?;
    let json = match raw {
        None => String::new(),
        Some(bytes) if field.binary => Sublayer::stored_value(&Value::Bytes(bytes.into())),
        Some(bytes) => String::from_utf8(bytes)
            .map_err(|_| SyncError::Crdt("invalid checkpoint data".into()))?,
    };
    prop.insert("value", json)?;
    Ok(())
}

pub(super) fn save(
    doc: &LoroDoc,
    id: &SublayerId,
    vv: &VersionVector,
    out: &mut Pack,
) -> Result<(), SyncError> {
    let key = name(id, vv);
    if out.contains_key(&key) || vv.is_empty() {
        return Ok(());
    }
    let f = doc.try_vv_to_frontiers(vv)?;
    if doc.try_frontiers_to_vv(&f)?.as_ref() != Some(vv) {
        return Err(SyncError::VersionNotAvailable(id.clone()));
    }
    // This is the disposable file reader in compact::pack. Leave it at
    // this checkpoint: the next export replays just the gap between them,
    // instead of returning to the head and walking back for every node.
    doc.checkout(&f)?;
    let bytes = doc.export(ExportMode::state_only(Some(&f)))?;
    let layer = Sublayer::from_snapshot(id.clone(), &bytes)?;
    let mut states = Vec::new();
    for path in layer.paths() {
        let Some(node) = layer.node_id(path) else {
            continue;
        };
        let Some(spec) = layer.spec(path) else {
            continue;
        };
        for (attr, a) in &spec.attrs {
            // Tracker measurements change attribute names on every analysis.
            // Deduplicate by the bytes themselves, never by name or node ID.
            let (binary, parts) = match a.value.as_ref() {
                Some(Value::Bytes(raw)) if raw.len() >= 16 * 1024 => (true, blocks(raw, out)),
                Some(v @ Value::FloatList(values)) if values.len() >= 2048 => {
                    (false, blocks(Sublayer::stored_value(v).as_bytes(), out))
                }
                _ => continue,
            };
            states.push(Field {
                peer: node.peer,
                counter: node.counter,
                attr: attr.to_string(),
                binary,
                parts,
            });
        }
    }
    let snapshot = if states.is_empty() {
        put(out, &bytes)
    } else {
        let scratch = LoroDoc::new();
        scratch.import(&bytes)?;
        for field in &states {
            state(&scratch, field, None)?;
        }
        scratch.commit();
        put(out, &scratch.export(ExportMode::state_only(None))?)
    };
    let entry = Entry { snapshot, states };
    let check = inflate(id, &entry, &mut |k| {
        out.get(k).map(|v| Cow::Borrowed(v.as_slice()))
    })?;
    if check.doc().get_deep_value() != layer.doc().get_deep_value() {
        return Err(SyncError::VersionNotAvailable(id.clone()));
    }
    out.insert(key, serde_json::to_vec(&entry).expect("checkpoint"));
    Ok(())
}

// Verification borrows blocks from the pending pack. Restoration owns the
// bytes read from disk. Both must apply the same checks to every block.
#[inline(never)]
fn inflate<'a>(
    id: &SublayerId,
    entry: &Entry,
    get: &mut dyn FnMut(&str) -> Option<Cow<'a, [u8]>>,
) -> Result<Sublayer, SyncError> {
    let missing = || SyncError::VersionNotAvailable(id.clone());
    let mut read = |hash: &str| {
        if hash.len() != 64 || !hash.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err(missing());
        }
        get(&format!("checkpoints/data/{hash}"))
            .filter(|blob| digest(blob) == hash)
            .ok_or_else(missing)
    };
    let bytes = read(&entry.snapshot)?;
    if entry.states.is_empty() {
        return Ok(Sublayer::from_snapshot(id.clone(), &bytes)?);
    }
    let doc = LoroDoc::new();
    doc.import(&bytes)?;
    drop(bytes);
    for field in &entry.states {
        let mut raw = Vec::new();
        for part in &field.parts {
            let block = read(part)?;
            if block.len() > 256 * 1024 {
                return Err(missing());
            }
            raw.try_reserve(block.len()).map_err(|_| missing())?;
            raw.extend_from_slice(&block);
        }
        state(&doc, field, Some(raw))?;
    }
    Ok(Sublayer::from_snapshot(
        id.clone(),
        &doc.export(ExportMode::state_only(None))?,
    )?)
}

/// Keep all blobs referenced by any live checkpoint. Never collect after
/// an unreadable index, or guess from a block's age or its owning branch.
pub(super) fn live_entries(
    history: &super::History,
    docs: &mut ProjectDocs,
    out: &Pack,
) -> Result<BTreeSet<String>, SyncError> {
    let mut live = BTreeSet::new();
    for line in history.lines() {
        for checkpoint in history.checkpoints(&line) {
            for (id, vv) in &checkpoint.version.sublayers {
                if vv.is_empty() {
                    continue;
                }
                let key = name(id, vv);
                if live.contains(&key) {
                    continue;
                }
                let stored;
                let data = if let Some(new) = out.get(&key) {
                    new
                } else {
                    stored = docs
                        .read(&key)
                        .map_err(|e| SyncError::Crdt(e.to_string()))?;
                    let Some(old) = stored.as_ref() else { continue };
                    old
                };
                let entry: Entry = serde_json::from_slice(data)
                    .map_err(|_| SyncError::VersionNotAvailable(id.clone()))?;
                live.insert(key);
                live.insert(format!("checkpoints/data/{}", entry.snapshot));
                for field in entry.states {
                    live.extend(
                        field
                            .parts
                            .into_iter()
                            .map(|hash| format!("checkpoints/data/{hash}")),
                    );
                }
            }
        }
    }
    Ok(live)
}

pub(super) fn read(
    path: &Path,
    id: &SublayerId,
    vv: &VersionVector,
) -> Result<Sublayer, SyncError> {
    let missing = || SyncError::VersionNotAvailable(id.clone());
    let mut docs = ProjectDocs::open(path).map_err(|_| missing())?;
    let bytes = docs
        .read(&name(id, vv))
        .ok()
        .flatten()
        .ok_or_else(missing)?;
    let entry = serde_json::from_slice(&bytes).map_err(|_| missing())?;
    inflate(id, &entry, &mut |k| {
        docs.read(k).ok().flatten().map(Cow::Owned)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn archived_values_use_the_existing_json_bytes() {
        for value in [
            Value::Bytes((0..=255).cycle().take(16384).collect::<Vec<u8>>().into()),
            Value::FloatList(vec![0.0, -0.0, 0.1, f64::MIN_POSITIVE, f64::MAX]),
        ] {
            assert_eq!(
                Sublayer::stored_value(&value).as_bytes(),
                serde_json::to_vec(&value).unwrap()
            );
        }
    }

    #[test]
    fn existing_checkpoint_names_keep_numeric_peer_order() {
        let id = SublayerId::root();
        let mut vv = VersionVector::new();
        for (counter, peer) in (1..).zip([10, 2, u64::MAX, 1, 0, 100]) {
            vv.insert(peer, counter);
            let peers: BTreeMap<_, _> = vv.iter().collect();
            let old = digest(&serde_json::to_vec(&(&id, peers)).unwrap());
            assert_eq!(name(&id, &vv), format!("checkpoints/nodes/{old}"));
        }
    }

    #[test]
    fn small_edits_to_large_states_share_unchanged_bytes() {
        let mut n = 197u64;
        let mut data = vec![0; 4 << 20];
        for b in data.as_chunks_mut::<8>().0 {
            n ^= n << 13;
            n ^= n >> 7;
            n ^= n << 17;
            b.copy_from_slice(&n.to_le_bytes());
        }
        let mut pack = Pack::new();
        let mut refs = 0;
        for i in 0..86 {
            data[(i * 47911) % (4 << 20)] ^= 1;
            let ids = blocks(&data, &mut pack);
            refs += serde_json::to_vec(&ids).unwrap().len();
            assert_eq!(
                ids.iter()
                    .map(|hash| pack[&format!("checkpoints/data/{hash}")].len())
                    .sum::<usize>(),
                data.len()
            );
        }
        let total = pack.values().map(Vec::len).sum::<usize>();
        eprintln!("86 states: {total} raw block bytes + {refs} index bytes");
        assert!(total < 30 << 20);
    }
}
