//! A sender must never advertise operations in a later packet.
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
