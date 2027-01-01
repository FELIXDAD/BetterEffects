//! A sender must never advertise operations in a later packet.
mod common;

use std::time::Duration;

use bae_model::loro::{ExportMode, LoroDoc, VersionVector};
use bae_sync::{
    ClientId, DirConfig, DirTransport, DocKey, DocSet, MemDocs, MemoryTransport, Message,
    SessionConfig, SyncError, SyncSession, Transport,
};

const LIMIT: usize = 1800;

fn key() -> DocKey {
    DocKey::parse("root").unwrap()
}

fn client(id: &str) -> ClientId {
    ClientId::new(id).unwrap()
}

fn edits() -> LoroDoc {
    let a = LoroDoc::new();
    let b = LoroDoc::new();
    a.set_peer_id(7).unwrap();
    b.set_peer_id(2).unwrap();
    // Concurrent operations, then edits that depend on the other author.
    let mut seed = 42u64;
    for i in 0..18 {
        let (source, other) = if i % 2 == 0 { (&a, &b) } else { (&b, &a) };
        let value: String = (0..1000)
            .map(|_| {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                char::from(b'0' + (seed >> 58) as u8)
            })
            .collect();
        source.get_map("m").insert(&format!("v{i}"), value).unwrap();
        source.commit();
        if i >= 1 {
            other
                .import(
                    &source
                        .export(ExportMode::updates(&other.oplog_vv()))
                        .unwrap(),
                )
                .unwrap();
        }
    }
    a
}

fn docs(source: &LoroDoc) -> MemDocs {
    let mut docs = MemDocs::new();
    docs.load(key(), &source.export(ExportMode::Snapshot).unwrap())
        .unwrap();
    docs
}

struct Link(MemoryTransport, usize);
impl Transport for Link {
    fn send(&mut self, msg: Message) -> Result<(), SyncError> {
        let size = msg.encoded_len();
        if size > LIMIT {
            return Err(SyncError::MessageTooLarge {
                doc: msg.doc().cloned(),
                size,
                max: LIMIT,
            });
        }
        if matches!(msg, Message::Updates { .. }) {
            self.1 += size;
        }
        self.0.send(msg)
    }
    fn recv(&mut self) -> Result<Option<Message>, SyncError> {
        self.0.recv()
    }
    fn max_message_size(&self) -> Option<usize> {
        Some(LIMIT)
    }
    fn backlog(&self) -> usize {
        self.1
    }
}

#[test]
fn background_export_keeps_the_frontier_and_does_not_commit_new_edits() {
    let source = edits();
    for i in 0..100 {
        source.get_map("m").insert(&format!("small{i}"), i).unwrap();
    }
    source.commit();
    let mut data = docs(&source);
    let doc = data.document(&key()).unwrap();
    let mut config = SessionConfig::new(client("sender"));
    config.min_send_interval = Duration::ZERO;
    config.max_backlog = Some(1);
    let mut sender = SyncSession::new(config);
    let (wake, ready) = std::sync::mpsc::channel();
    sender.export_in_background(std::sync::Arc::new(move || {
        let _ = wake.send(());
    }));
    let (a, mut b) = MemoryTransport::pair();
    let mut link = Link(a, 0);
    b.send(Message::hello(client("reader"), vec![])).unwrap();
    let copy = LoroDoc::new();
    let mut frames = 0;
    for pump in 0..100 {
        link.1 = 0;
        let outcome = sender.pump(&mut data, &mut link).unwrap();
        assert!(outcome.errors.is_empty(), "{:?}", outcome.errors);
        if pump == 0 {
            assert_eq!(link.1, 0);
            assert!(!sender.unsynced(&data).is_empty());
            doc.get_map("m").insert("during", 5).unwrap();
            ready.recv_timeout(Duration::from_secs(10)).unwrap();
            assert_eq!(doc.get_pending_txn_len(), 1);
            doc.commit();
            continue;
        }
        if link.1 == 0 {
            ready.recv_timeout(Duration::from_secs(10)).unwrap();
            continue;
        }
        while let Some(msg) = b.recv().unwrap() {
            if let Message::Updates { version, data, .. } = msg {
                copy.import(&data).unwrap();
                assert_eq!(copy.oplog_vv(), version);
                frames += 1;
            }
        }
        if sender.unsynced(&data).is_empty() {
            break;
        }
    }
    assert!(frames > 2);
    assert_eq!(doc.oplog_vv(), copy.oplog_vv());
    assert_eq!(doc.get_deep_value(), copy.get_deep_value());
}

#[test]
fn background_export_restarts_after_reset_then_sends_a_hot_scalar_inline() {
    let source = LoroDoc::new();
    for i in 0..80 {
        source.get_map("m").insert(&format!("v{i}"), i).unwrap();
    }
    let mut data = docs(&source);
    let mut config = SessionConfig::new(client("sender"));
    config.min_send_interval = Duration::ZERO;
    let mut sender = SyncSession::new(config);
    let (wake, ready) = std::sync::mpsc::channel();
    sender.export_in_background(std::sync::Arc::new(move || {
        let _ = wake.send(());
    }));
    let (mut a, mut b) = MemoryTransport::pair();
    b.send(Message::hello(client("old"), vec![])).unwrap();
    sender.pump(&mut data, &mut a).unwrap();
    ready.recv_timeout(Duration::from_secs(10)).unwrap();
    sender.reset();
    let small = LoroDoc::new();
    small.get_map("m").insert("new", 1).unwrap();
    let mut replacement = docs(&small);
    let (mut a, mut b) = MemoryTransport::pair();
    b.send(Message::hello(client("new"), vec![])).unwrap();
    sender.pump(&mut replacement, &mut a).unwrap();
    assert_eq!(sender.stats().bytes_sent, 0);
    ready.recv_timeout(Duration::from_secs(10)).unwrap();
    sender.pump(&mut replacement, &mut a).unwrap();
    let first = sender.stats().bytes_sent;
    assert!(first > 0);
    let doc = replacement.document(&key()).unwrap();
    doc.get_map("m").insert("hot", 2).unwrap();
    doc.commit();
    sender.pump(&mut replacement, &mut a).unwrap();
    assert!(sender.stats().bytes_sent > first);
    let copy = LoroDoc::new();
    while let Some(msg) = b.recv().unwrap() {
        if let Message::Updates { data, .. } = msg {
            copy.import(&data).unwrap();
        }
    }
    assert_eq!(copy.oplog_vv(), doc.oplog_vv());
    assert_eq!(copy.get_deep_value(), doc.get_deep_value());

    // A one-op paste is not necessarily a small edit.
    doc.get_map("m")
        .insert("paste", "x".repeat(1 << 20))
        .unwrap();
    doc.commit();
    let before = sender.stats().bytes_sent;
    sender.pump(&mut replacement, &mut a).unwrap();
    assert_eq!(sender.stats().bytes_sent, before);
    ready.recv_timeout(Duration::from_secs(10)).unwrap();
    sender.pump(&mut replacement, &mut a).unwrap();
    assert!(sender.stats().bytes_sent > before);
}

#[test]
fn background_export_rejects_another_document_even_with_an_identical_clock() {
    let make = |value| {
        let doc = LoroDoc::new();
        doc.set_peer_id(7).unwrap();
        doc.get_map("m").insert("v", value).unwrap();
        docs(&doc)
    };
    let mut old = make(1);
    let mut new = make(2);
    assert_eq!(old.version(&key()), new.version(&key()));
    let mut sender = SyncSession::new(SessionConfig::new(client("sender")));
    let (wake, ready) = std::sync::mpsc::channel();
    sender.export_in_background(std::sync::Arc::new(move || {
        let _ = wake.send(());
    }));
    let (mut a, mut b) = MemoryTransport::pair();
    b.send(Message::hello(client("reader"), vec![])).unwrap();
    sender.pump(&mut old, &mut a).unwrap();
    ready.recv_timeout(Duration::from_secs(10)).unwrap();
    sender.pump(&mut new, &mut a).unwrap();
    assert_eq!(sender.stats().bytes_sent, 0);
    ready.recv_timeout(Duration::from_secs(10)).unwrap();
    sender.pump(&mut new, &mut a).unwrap();
    let copy = LoroDoc::new();
    while let Some(msg) = b.recv().unwrap() {
        if let Message::Updates { data, .. } = msg {
            copy.import(&data).unwrap();
        }
    }
    assert_eq!(
        copy.get_deep_value(),
        new.document(&key()).unwrap().get_deep_value()
    );
}

#[test]
fn background_export_flush_includes_the_last_edit_even_with_a_pending_job() {
    let source = LoroDoc::new();
    source.get_map("m").insert("one", 1).unwrap();
    let mut data = docs(&source);
    let doc = data.document(&key()).unwrap();
    let mut sender = SyncSession::new(SessionConfig::new(client("sender")));
    sender.export_in_background(std::sync::Arc::new(|| {}));
    let (mut a, mut b) = MemoryTransport::pair();
    b.send(Message::hello(client("reader"), vec![])).unwrap();
    sender.pump(&mut data, &mut a).unwrap();
    assert_eq!(sender.stats().bytes_sent, 0);
    doc.get_map("m").insert("last", 2).unwrap();
    doc.commit();
    sender.flush(&data, &mut a).unwrap();
    let copy = LoroDoc::new();
    while let Some(msg) = b.recv().unwrap() {
        if let Message::Updates { data, .. } = msg {
            copy.import(&data).unwrap();
        }
    }
    assert_eq!(copy.oplog_vv(), doc.oplog_vv());
    assert_eq!(copy.get_deep_value(), doc.get_deep_value());
}

#[test]
fn background_export_sends_a_single_large_edit_before_the_requested_snapshot() {
    let source = LoroDoc::new();
    source
        .get_map("m")
        .insert("large", "a".repeat(4 << 20))
        .unwrap();
    let mut data = docs(&source);
    let mut sender = SyncSession::new(SessionConfig::new(client("sender")));
    let (wake, ready) = std::sync::mpsc::channel();
    sender.export_in_background(std::sync::Arc::new(move || {
        let _ = wake.send(());
    }));
    let (mut a, mut b) = MemoryTransport::pair();
    b.send(Message::hello(client("folder"), vec![])).unwrap();
    b.send(Message::SnapshotRequest { doc: key() }).unwrap();
    sender.pump(&mut data, &mut a).unwrap();
    assert_eq!(sender.pending_snapshot_requests(), 1);
    ready.recv_timeout(Duration::from_secs(10)).unwrap();
    sender.pump(&mut data, &mut a).unwrap();
    assert_eq!(sender.pending_snapshot_requests(), 0);
    let mut order = vec![];
    while let Some(msg) = b.recv().unwrap() {
        match msg {
            Message::Updates { .. } => order.push("update"),
            Message::Snapshot { .. } => order.push("snapshot"),
            _ => {}
        }
    }
    assert_eq!(order, ["update", "snapshot"]);
}

// The link accepts the entire document. The sender must still aim at 8 MiB.
#[test]
fn the_first_update_is_bounded_even_on_an_unlimited_link() {
    use bae_model::loro::LoroValue;
    let mut data = docs(&LoroDoc::new());
    let source = data.document(&key()).unwrap();
    let mut rng = common::Rng::new(72);
    for i in 0..19 {
        let n = if i == 18 { 9 << 20 } else { 1 << 20 };
        let mut bytes = vec![0u8; n];
        for chunk in bytes.as_chunks_mut::<8>().0 {
            *chunk = rng.next().to_le_bytes();
        }
        source
            .get_map("m")
            .insert(&format!("v{i}"), LoroValue::Binary(bytes.into()))
            .unwrap();
    }
    source.commit();
    let (mut a, mut b) = MemoryTransport::pair();
    let mut sender = SyncSession::new(SessionConfig::new(client("sender")));
    b.send(Message::hello(client("reader"), vec![])).unwrap();
    let out = sender.pump(&mut data, &mut a).unwrap();
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    let mut count = 0;
    let copy = LoroDoc::new();
    while let Some(msg) = b.recv().unwrap() {
        let size = msg.encoded_len();
        if let Message::Updates { data, version, .. } = msg {
            let single = copy.oplog_vv().get_missing_span(&version);
            if size > 8 << 20 {
                assert_eq!(single.len(), 1);
                assert_eq!(single[0].counter.end - single[0].counter.start, 1);
                assert_eq!(single[0].counter.start, 18);
            }
            if count == 0 {
                assert!((6 << 20..=8 << 20).contains(&size), "{size}");
            }
            copy.import(&data).unwrap();
            assert_eq!(copy.oplog_vv(), version);
            count += 1;
        }
    }
    assert!(count >= 4);
    assert_eq!(copy.get_deep_value(), source.get_deep_value());

    // Repair is one atomic file replacement, so a snapshot that fits
    // remains preferable even though the wire update needed several parts.
    let tmp = tempfile::tempdir().unwrap();
    let mut folder =
        DirTransport::open(tmp.path(), client("writer"), DirConfig::default()).unwrap();
    assert!(!folder.send_snapshot_of(&key(), &source));
}

#[test]
fn a_folder_repairs_from_ranges_without_a_whole_snapshot() {
    let tmp = tempfile::tempdir().unwrap();
    let config = DirConfig {
        poll_interval: Duration::ZERO,
        watch: false,
        record_limit: LIMIT,
        ..DirConfig::default()
    };
    let mut dir = DirTransport::open(tmp.path(), client("writer"), config.clone()).unwrap();
    let source = edits();
    assert!(dir.send_snapshot_of(&key(), &source));
    assert!(dir.stats().records_written > 1);
    assert!(dir.notes().not_written.is_empty());
    dir.close().unwrap();
    let mut reader = SyncSession::new(SessionConfig::new(client("reader")));
    let mut other = DirTransport::open(tmp.path(), client("reader"), config).unwrap();
    let mut copy = MemDocs::new();
    for _ in 0..6 {
        reader.pump(&mut copy, &mut other).unwrap();
    }
    let copy = copy.get(&key()).unwrap();
    assert_eq!(copy.oplog_vv(), source.oplog_vv());
    assert_eq!(copy.get_deep_value(), source.get_deep_value());
}

#[test]
fn each_wire_update_is_a_causal_prefix_even_on_a_slow_link() {
    let original = edits();
    let mut data = docs(&original);
    let mut config = SessionConfig::new(client("sender"));
    config.min_send_interval = Duration::ZERO;
    config.max_backlog = Some(1);
    let mut sender = SyncSession::new(config);
    let (a, mut b) = MemoryTransport::pair();
    let mut link = Link(a, 0);
    let copy = LoroDoc::new();
    let mut reader = SyncSession::new(SessionConfig::new(client("reader")));
    reader.pump(&mut MemDocs::new(), &mut b).unwrap();
    let mut packets = 0;
    for _ in 0..32 {
        link.1 = 0;
        let outcome = sender.pump(&mut data, &mut link).unwrap();
        assert!(outcome.errors.is_empty(), "{:?}", outcome.errors);
        let mut count = 0;
        while let Some(msg) = b.recv().unwrap() {
            let bytes = msg.encode();
            assert!(bytes.len() <= LIMIT);
            if let Message::Updates { version, data, .. } = Message::decode(&bytes).unwrap() {
                assert!(!copy.oplog_vv().includes_vv(&version));
                copy.import(&data).unwrap();
                assert_eq!(copy.oplog_vv(), version);
                if let Ok(folder) = std::env::var("BAE_PACKET_DIR") {
                    std::fs::write(format!("{folder}/{packets:03}"), bytes).unwrap();
                }
                count += 1;
                packets += 1;
            }
        }
        assert_eq!(count, 1);
        if sender.unsynced(&data).is_empty() {
            break;
        }
    }
    assert!(packets > 1);
    assert_eq!(copy.oplog_vv(), original.oplog_vv());
    assert_eq!(copy.get_deep_value(), original.get_deep_value());
}

#[test]
fn both_append_and_repair_fit_old_folder_records() {
    let tmp = tempfile::tempdir().unwrap();
    let config = DirConfig {
        poll_interval: Duration::ZERO,
        watch: false,
        record_limit: LIMIT,
        ..DirConfig::default()
    };
    let mut dir = DirTransport::open(tmp.path(), client("writer"), config.clone()).unwrap();
    let mut sender = SyncSession::new(SessionConfig::new(client("writer")));
    let original = edits();
    let mut data = docs(&original);
    for _ in 0..4 {
        sender.pump(&mut data, &mut dir).unwrap();
    }
    assert!(dir.stats().records_written > 1);
    assert!(dir.notes().not_written.is_empty());
    let path = dir.log_path(&key());
    std::fs::remove_file(&path).unwrap();
    data.get(&key())
        .unwrap()
        .get_map("m")
        .insert("extra", 123)
        .unwrap();
    data.get(&key()).unwrap().commit();
    for _ in 0..6 {
        sender.pump(&mut data, &mut dir).unwrap();
    }
    sender.flush(&data, &mut dir).unwrap();
    assert!(dir.notes().not_written.is_empty());
    assert!(path.exists());
    dir.close().unwrap();
    let mut reader = SyncSession::new(SessionConfig::new(client("reader")));
    let mut other = DirTransport::open(tmp.path(), client("reader"), config).unwrap();
    let mut copy = MemDocs::new();
    for _ in 0..6 {
        reader.pump(&mut copy, &mut other).unwrap();
    }
    assert_eq!(copy.version(&key()), data.version(&key()));
    assert_eq!(
        copy.get(&key()).unwrap().get_deep_value(),
        data.get(&key()).unwrap().get_deep_value()
    );
}

#[test]
fn one_huge_value_names_the_layer_and_attribute_and_does_not_send_the_suffix() {
    let source = LoroDoc::new();
    let tree = source.get_tree("prims");
    let layer = tree.create(None).unwrap();
    let meta = tree.get_meta(layer).unwrap();
    meta.insert("type", "Layer").unwrap();
    meta.insert("name", "Card").unwrap();
    let child = tree.create(layer).unwrap();
    let fx = tree.get_meta(child).unwrap();
    fx.insert("name", "Tint").unwrap();
    let state = fx
        .ensure_mergeable_map("attrs")
        .unwrap()
        .ensure_mergeable_map("state")
        .unwrap();
    let mut seed = 42u64;
    let big: String = (0..16000)
        .map(|_| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            char::from(b'0' + (seed >> 58) as u8)
        })
        .collect();
    state.insert("value", big).unwrap();
    meta.insert("later", true).unwrap();
    let mut data = docs(&source);
    let mut sender = SyncSession::new(SessionConfig::new(client("sender")));
    let (a, mut b) = MemoryTransport::pair();
    let mut link = Link(a, 0);
    SyncSession::new(SessionConfig::new(client("reader")))
        .pump(&mut MemDocs::new(), &mut b)
        .unwrap();
    let out = sender.pump(&mut data, &mut link).unwrap();
    assert!(matches!(
        out.errors.as_slice(),
        [SyncError::MessageTooLarge { .. }]
    ));
    assert_eq!(sender.oversized_edit(), Some("Card / Tint / state"));
    assert_eq!(sender.unsynced(&data), [key()]);
    let copy = LoroDoc::new();
    while let Some(msg) = b.recv().unwrap() {
        if let Message::Updates { version, data, .. } = msg {
            copy.import(&data).unwrap();
            assert_eq!(copy.oplog_vv(), version);
        }
    }
    assert!(
        copy.get_tree("prims")
            .get_meta(layer)
            .unwrap()
            .get("later")
            .is_none()
    );
    assert!(sender.pump(&mut data, &mut link).unwrap().errors.is_empty());
}

#[test]
fn no_delta_claims_a_missing_shallow_base() {
    let full = edits();
    let shallow = full
        .export(ExportMode::shallow_snapshot(&full.oplog_frontiers()))
        .unwrap();
    let mut data = MemDocs::new();
    data.load(key(), &shallow).unwrap();
    assert_ne!(
        data.get(&key()).unwrap().shallow_since_vv().to_vv(),
        VersionVector::new()
    );
    let mut sender = SyncSession::new(SessionConfig::new(client("sender")));
    let (mut link, mut b) = MemoryTransport::pair();
    SyncSession::new(SessionConfig::new(client("reader")))
        .pump(&mut MemDocs::new(), &mut b)
        .unwrap();
    let outcome = sender.pump(&mut data, &mut link).unwrap();
    assert!(outcome.errors.is_empty(), "{:?}", outcome.errors);
    let joined = LoroDoc::new();
    while let Some(msg) = b.recv().unwrap() {
        match msg {
            Message::Snapshot { version, data, .. } => {
                joined.import(&data).unwrap();
                assert_eq!(version, joined.oplog_vv());
            }
            Message::Updates { .. } => panic!("no updates without a baseline"),
            _ => {}
        }
    }
    assert_eq!(
        joined.get_deep_value_with_id(),
        full.get_deep_value_with_id()
    );
    assert_eq!(joined.oplog_vv(), full.oplog_vv());
}

#[test]
fn shallow_join_supplies_the_floor_before_the_tail_on_main_and_branches() {
    use bae_model::SublayerId;
    use bae_sync::BranchId;
    let branch = DocKey::branch(&BranchId::parse("alternate").unwrap(), &SublayerId::root());
    for doc in [key(), branch] {
        let d = LoroDoc::new();
        let m = d.get_map("props");
        m.insert("base", 10).unwrap();
        d.commit();
        let old = d.oplog_vv();
        m.insert("earlier", 20).unwrap();
        m.insert("root", 30).unwrap();
        d.commit();
        let cut = d.oplog_frontiers();
        m.insert("later", 40).unwrap();
        d.commit();
        let mut source = MemDocs::new();
        source
            .load(
                doc.clone(),
                &d.export(ExportMode::shallow_snapshot(&cut)).unwrap(),
            )
            .unwrap();
        assert!(!old.includes_vv(&source.get(&doc).unwrap().shallow_since_vv().to_vv()));
        for known in [VersionVector::new(), old] {
            let mut session = SyncSession::new(SessionConfig::new(client("sender")));
            let (mut link, mut reader) = MemoryTransport::pair();
            reader
                .send(Message::Hello {
                    protocol: bae_sync::PROTOCOL_VERSION,
                    client: client("reader"),
                    versions: vec![(doc.clone(), known)],
                    seq: 1,
                    ack: None,
                })
                .unwrap();
            let out = session.pump(&mut source, &mut link).unwrap();
            assert!(out.errors.is_empty(), "{:?}", out.errors);
            let mut order = vec![];
            let copy = LoroDoc::new();
            while let Some(msg) = reader.recv().unwrap() {
                let snapshot = matches!(msg, Message::Snapshot { .. });
                if let Message::Snapshot { version, data, .. }
                | Message::Updates { version, data, .. } = msg
                {
                    order.push(snapshot);
                    copy.import(&data).unwrap();
                    assert_eq!(copy.oplog_vv(), version);
                }
            }
            assert_eq!(order, [true, false]);
            assert_eq!(copy.get_deep_value_with_id(), d.get_deep_value_with_id());
        }
    }
}

#[test]
fn shallow_join_refuses_an_unmerged_offline_writer_even_on_snapshot_request() {
    let full = edits();
    let mut source = MemDocs::new();
    source
        .load(
            key(),
            &full
                .export(ExportMode::shallow_snapshot(&full.oplog_frontiers()))
                .unwrap(),
        )
        .unwrap();
    let offline = LoroDoc::new();
    offline.get_map("props").insert("local", 1).unwrap();
    offline.commit();
    let mut session = SyncSession::new(SessionConfig::new(client("sender")));
    let (mut link, mut peer) = MemoryTransport::pair();
    peer.send(Message::Hello {
        protocol: bae_sync::PROTOCOL_VERSION,
        client: client("reader"),
        versions: vec![(key(), offline.oplog_vv())],
        seq: 1,
        ack: None,
    })
    .unwrap();
    peer.send(Message::SnapshotRequest { doc: key() }).unwrap();
    let out = session.pump(&mut source, &mut link).unwrap();
    assert!(
        out.errors
            .iter()
            .any(|e| matches!(e, SyncError::SnapshotRequired(_)))
    );
    assert_eq!(session.unsynced(&source), [key()]);
    while let Some(msg) = peer.recv().unwrap() {
        assert!(!matches!(
            msg,
            Message::Snapshot { .. } | Message::Updates { .. }
        ));
    }
}

#[test]
fn an_existing_reader_advances_across_a_pruned_prefix_but_never_loses_local_work() {
    let source = LoroDoc::new();
    let map = source.get_map("props");
    map.insert("old", 1).unwrap();
    source.commit();
    let old = source.export(ExportMode::Snapshot).unwrap();
    for i in 2..8 {
        map.insert(&format!("v{i}"), i).unwrap();
        source.commit();
    }
    let base = source.export(ExportMode::state_only(None)).unwrap();
    let v = source.oplog_vv();
    map.insert("tail", 8).unwrap();
    source.commit();
    let tail = source.export(ExportMode::updates(&v)).unwrap();
    for diverged in [false, true] {
        let mut relay = MemDocs::new();
        relay.load(key(), &old).unwrap();
        let mut stage = bae_model::Stage::new();
        stage.import(&key(), &old).unwrap();
        for docs in [&mut relay as &mut dyn DocSet, &mut stage] {
            let d = docs.document(&key()).unwrap();
            if diverged {
                d.get_map("props").insert("offline", true).unwrap();
                d.commit();
            }
            let before = d.get_deep_value_with_id();
            let result = docs.import_batch(
                &key(),
                &[(v.clone(), base.clone()), (source.oplog_vv(), tail.clone())],
            );
            let current = docs.document(&key()).unwrap();
            if diverged {
                assert!(result.is_err());
                assert_eq!(current.get_deep_value_with_id(), before);
            } else {
                result.unwrap();
                assert_eq!(current.oplog_vv(), source.oplog_vv());
                // Stage opens two empty schema roots that a raw LoroDoc
                // does not. Materialize both before comparing all IDs.
                for side in [&source, &current] {
                    side.get_map("meta");
                    side.get_tree("prims");
                }
                assert_eq!(
                    current.get_deep_value_with_id(),
                    source.get_deep_value_with_id()
                );
            }
        }
    }
}

#[test]
fn old_hello_with_a_gap_requires_an_upgrade_until_the_reader_catches_up() {
    let d = LoroDoc::new();
    let m = d.get_map("props");
    m.insert("a", 1).unwrap();
    d.commit();
    let prior = d.oplog_vv();
    for i in 2..6 {
        m.insert("a", i).unwrap();
        d.commit();
    }
    let mut docs = MemDocs::new();
    docs.load(key(), &d.export(ExportMode::state_only(None)).unwrap())
        .unwrap();
    let mut session = SyncSession::new(SessionConfig::new(client("current")));
    let (mut link, mut old) = MemoryTransport::pair();
    for (seq, vv, needs) in [
        (1, VersionVector::new(), false),
        (2, prior, true),
        (3, d.oplog_vv(), false),
    ] {
        old.send(Message::Hello {
            protocol: 2,
            client: client("older"),
            versions: vec![(key(), vv)],
            seq,
            ack: None,
        })
        .unwrap();
        session.pump(&mut docs, &mut link).unwrap();
        assert_eq!(session.needs_history_upgrade(), needs);
    }
}

fn packets(source: &mut dyn DocSet) -> Vec<Message> {
    let (a, mut b) = MemoryTransport::pair();
    let mut sender = SyncSession::new(SessionConfig::new(client("sender")));
    let mut link = Link(a, 0);
    b.send(Message::hello(client("reader"), vec![])).unwrap();
    let out = sender.pump(source, &mut link).unwrap();
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    let mut packets = vec![];
    while let Some(msg) = b.recv().unwrap() {
        if matches!(msg, Message::Updates { .. }) {
            packets.push(Message::decode(&msg.encode()).unwrap());
        }
    }
    assert!(packets.len() > 1);
    packets
}

#[test]
fn three_offline_authors_rejoin_at_every_packet_boundary() {
    let mut cuts = 0;
    for seed in 0..200 {
        let mut rng = common::Rng::new(seed);
        let authors = [LoroDoc::new(), LoroDoc::new(), LoroDoc::new()];
        for (i, doc) in authors.iter().enumerate() {
            doc.set_peer_id(i as u64 + 1).unwrap();
        }
        // Every writer edits alone first. Then go on and offline, overwriting
        // some shared fields as well as writing independent values.
        for n in 0..15 {
            let i = if n < 3 { n } else { rng.below(3) };
            let doc = &authors[i];
            if n >= 3 && rng.chance(55) {
                let other = &authors[(i + 1 + rng.below(2)) % 3];
                doc.import(&other.export(ExportMode::updates(&doc.oplog_vv())).unwrap())
                    .unwrap();
            }
            let name = if rng.chance(30) {
                "shared".into()
            } else {
                format!("field{n}")
            };
            let value: String = (0..400 + rng.below(300))
                .map(|_| char::from(b'0' + rng.below(64) as u8))
                .collect();
            doc.get_map("m").insert(&name, value).unwrap();
            doc.commit();
        }
        let merged = LoroDoc::new();
        for doc in &authors {
            merged
                .import(&doc.export(ExportMode::all_updates()).unwrap())
                .unwrap();
        }
        let expected = merged.get_deep_value();
        let version = merged.oplog_vv();
        for doc in &authors {
            doc.import(&merged.export(ExportMode::updates(&doc.oplog_vv())).unwrap())
                .unwrap();
            assert_eq!(doc.oplog_vv(), version);
            assert_eq!(doc.get_deep_value(), expected);
        }
        let mut source = docs(&merged);
        let prefix = LoroDoc::new();
        for msg in packets(&mut source) {
            let Message::Updates {
                data,
                version: reached,
                ..
            } = msg
            else {
                unreachable!()
            };
            prefix.import(&data).unwrap();
            assert_eq!(prefix.oplog_vv(), reached, "seed {seed}");
            // Drop every remaining frame. The new sender sees only the
            // receiver's Hello; no in-flight state crosses this boundary.
            let mut receiver = docs(&prefix);
            let mut sender = SyncSession::new(SessionConfig::new(client("sender")));
            let mut reader = SyncSession::new(SessionConfig::new(client("reader")));
            let (a, mut b) = MemoryTransport::pair();
            let mut link = Link(a, 0);
            for _ in 0..2 {
                let out = reader.pump(&mut receiver, &mut b).unwrap();
                assert!(out.errors.is_empty(), "seed {seed}: {:?}", out.errors);
                let out = sender.pump(&mut source, &mut link).unwrap();
                assert!(out.errors.is_empty(), "seed {seed}: {:?}", out.errors);
            }
            let copy = receiver.get(&key()).unwrap();
            assert_eq!(copy.oplog_vv(), version, "seed {seed}, cut {cuts}");
            assert_eq!(copy.get_deep_value(), expected, "seed {seed}, cut {cuts}");
            cuts += 1;
        }
    }
    eprintln!("200 projects, {cuts} reconnects");
}

#[test]
fn a_thousand_layer_transaction_can_be_saved_and_undone_mid_transfer() {
    use bae_model::{Op, PrimType, Specifier, Stage, project::Project};
    let create = |path| Op::CreatePrim {
        path,
        specifier: Specifier::Def,
        prim_type: Some(PrimType::new("Layer")),
        index: None,
    };
    let mut source = Stage::new();
    source
        .transact(&common::author("alice"), "paste", |tx| {
            for i in 0..1000 {
                tx.apply(create(common::p(&format!("/layer{i}"))))?;
            }
            Ok::<_, bae_model::ModelError>(())
        })
        .unwrap();
    let packets = packets(&mut source);
    let (first, rest) = packets.split_at(packets.len() / 2);
    let mut partial = Stage::new();
    let import = |stage: &mut Stage, msgs: &[Message]| {
        for msg in msgs {
            let Message::Updates { doc, data, version } = msg else {
                unreachable!()
            };
            stage.import(doc, data).unwrap();
            assert!(stage.version(doc).unwrap().includes_vv(version));
        }
    };
    import(&mut partial, first);
    let before = common::fingerprint(&partial);
    assert_ne!(before, common::fingerprint(&Stage::new()));
    assert_ne!(before, common::fingerprint(&source));
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("partial.bae");
    Project::from_stage(partial).save_as(&path).unwrap();
    let mut opened = Project::open(&path).unwrap();
    assert_eq!(common::fingerprint(&opened.stage), before);
    let me = common::author("bob");
    assert!(opened.stage.undo(&me).is_none());
    opened
        .stage
        .transact(&me, "local", |tx| tx.apply(create(common::p("/local"))))
        .unwrap();
    assert!(opened.stage.undo(&me).is_some());
    assert_eq!(common::fingerprint(&opened.stage), before);
    opened.save().unwrap();
    drop(opened);
    let mut reopened = Project::open(&path).unwrap();
    import(&mut reopened.stage, rest);
    assert_eq!(
        common::fingerprint(&reopened.stage),
        common::fingerprint(&source)
    );
}

#[test]
fn legacy_reader_below_the_floor_gets_no_repeated_snapshots_for_five_minutes() {
    let source = LoroDoc::new();
    source.get_map("props").insert("a", 1).unwrap();
    source.commit();
    let behind = source.oplog_vv();
    for n in 2..8 {
        source.get_map("props").insert("a", n).unwrap();
        source.commit();
    }
    let mut docs = MemDocs::new();
    docs.load(key(), &source.export(ExportMode::state_only(None)).unwrap())
        .unwrap();
    let (mut link, mut legacy) = MemoryTransport::pair();
    let mut current = SyncSession::new(SessionConfig::new(client("current")));
    let start = std::time::Instant::now();
    for seq in 1..=301 {
        legacy
            .send(Message::Hello {
                protocol: 2,
                client: client("legacy"),
                versions: vec![(key(), behind.clone())],
                seq,
                ack: None,
            })
            .unwrap();
        legacy
            .send(Message::SnapshotRequest { doc: key() })
            .unwrap();
        current
            .pump_at(
                &mut docs,
                &mut link,
                start + std::time::Duration::from_secs(seq - 1),
            )
            .unwrap();
        assert!(current.needs_history_upgrade());
        while let Some(m) = legacy.recv().unwrap() {
            assert!(!matches!(
                m,
                Message::Snapshot { .. } | Message::Updates { .. }
            ));
        }
    }
    assert_eq!(current.stats().bytes_sent, 0);
    assert_eq!(current.unsynced(&docs), [key()]);
}

#[test]
fn a_departed_writer_is_named_from_their_log_until_the_gap_is_resolved() {
    let dir = tempfile::tempdir().unwrap();
    let config = DirConfig {
        poll_interval: Duration::ZERO,
        watch: false,
        ..Default::default()
    };
    let author = bae_model::AuthorId::system();
    let mut history = bae_sync::History::new();
    history
        .note_reader(&author, &client("other"), "Robin")
        .unwrap();
    let d = LoroDoc::new();
    d.get_map("props").insert("x", 0).unwrap();
    d.commit();
    let old = LoroDoc::from_snapshot(&d.export(ExportMode::Snapshot).unwrap()).unwrap();
    old.get_map("props").insert("offline", true).unwrap();
    old.commit();
    let mut writer = DirTransport::open(dir.path(), client("other"), config.clone()).unwrap();
    writer
        .send(Message::Updates {
            doc: key(),
            version: old.oplog_vv(),
            data: old.export(ExportMode::updates(&d.oplog_vv())).unwrap(),
        })
        .unwrap();
    writer.close().unwrap();
    drop(writer);
    for i in 1..=4 {
        d.get_map("props").insert("x", i).unwrap();
        d.commit();
    }
    let mut docs = MemDocs::new();
    docs.load(key(), &d.export(ExportMode::state_only(None)).unwrap())
        .unwrap();
    let mut link = DirTransport::open(dir.path(), client("current"), config).unwrap();
    let hello = |link: &mut DirTransport, v| {
        link.send(Message::Hello {
            protocol: 3,
            client: client("current"),
            versions: vec![(key(), v)],
            seq: 1,
            ack: None,
        })
        .unwrap()
    };
    let _ = link.recv().unwrap();
    hello(&mut link, d.oplog_vv());
    assert_eq!(
        history.unmerged_writer(&docs, &link.notes()).as_deref(),
        Some("Robin")
    );
    d.import(&old.export(ExportMode::Snapshot).unwrap())
        .unwrap();
    hello(&mut link, d.oplog_vv());
    assert!(history.unmerged_writer(&docs, &link.notes()).is_none());
}
