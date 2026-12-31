#[path = "../tests/common/mod.rs"]
mod common;
use bae_model::{AuthorId, CommandRegistry, PrimPath, Project, Stage, SublayerId, Value};
use bae_sync::{ClientId, History, HistoryRetention, Line, SessionConfig, SyncSession};
use serde_json::json;
use std::path::Path;
use std::time::{Duration, Instant};
fn change(commands: &CommandRegistry, stage: &mut Stage, path: &PrimPath, key: &str, value: f64) {
    commands.execute(stage, &AuthorId::new("user:speed").unwrap(), "attr.set",
        serde_json::json!({"path": path, "attr": key, "value": {"type": "float", "value": value}})).unwrap();
}

fn exchange(count: usize) {
    let commands = CommandRegistry::with_builtins();
    let base = common::base_snapshots();
    let mut a = common::client_stage(&base);
    let mut b = common::client_stage(&base);
    a.set_edit_target(&SublayerId::root()).unwrap();
    let net = common::SimNet::new(73, common::Conditions::PERFECT);
    let (mut x, mut y) = net.link();
    let make = |name| SyncSession::new(SessionConfig::new(ClientId::new(name).unwrap()));
    let (mut left, mut right) = (make("sender"), make("receiver"));
    let begin = Instant::now();
    for _ in 0..6 {
        assert!(
            left.pump_at(&mut a, &mut x, net.instant(begin))
                .unwrap()
                .errors
                .is_empty()
        );
        net.tick();
        assert!(
            right
                .pump_at(&mut b, &mut y, net.instant(begin))
                .unwrap()
                .errors
                .is_empty()
        );
        net.tick();
    }
    let path = common::p("/comps/main/layers/title");
    let mut send = Duration::ZERO;
    let mut receive = Duration::ZERO;
    for i in 0..count {
        let value = (i % 97) as f64 + 0.25;
        change(&commands, &mut a, &path, "opacity", value);
        let start = Instant::now();
        let out = left.pump_at(&mut a, &mut x, net.instant(begin)).unwrap();
        send += start.elapsed();
        assert!(out.errors.is_empty());
        net.tick();
        let start = Instant::now();
        let got = right.pump_at(&mut b, &mut y, net.instant(begin)).unwrap();
        receive += start.elapsed();
        assert!(got.errors.is_empty());
        net.tick();
        assert_eq!(
            b.prim(&path).unwrap().value("opacity").unwrap().as_f64(),
            Some(value)
        );
    }
    assert_eq!(common::fingerprint(&a), common::fingerprint(&b));
    println!(
        "exchange changes={} sent_us={} received_us={} sum_us={}",
        count,
        send.as_micros(),
        receive.as_micros(),
        (send + receive).as_micros()
    );
}

fn sample(file: &Path) {
    let mut project = Project::new();
    let mut history = History::new();
    let who = AuthorId::system();
    let commands = CommandRegistry::with_builtins();
    for i in 0..1000 {
        commands
            .execute(
                &mut project.stage,
                &who,
                "prim.create",
                json!({
                    "path": format!("/L{i}"), "prim_type": "Layer"
                }),
            )
            .unwrap();
    }
    let mut data = vec![0u8; 512 * 1024];
    let mut r = common::Rng::new(943);
    for chunk in data.chunks_exact_mut(8) {
        chunk.copy_from_slice(&r.next().to_le_bytes());
    }
    for i in 0..12 {
        data[i * 33701] ^= 1;
        commands
            .execute(
                &mut project.stage,
                &who,
                "attr.set",
                json!({
                    "path": "/L1", "attr": "state", "value": Value::Bytes(data.clone().into())
                }),
            )
            .unwrap();
        if i % 2 == 0 {
            history
                .create_checkpoint(&Line::Main, &project.stage, &who, &format!("Node{i}"), "")
                .unwrap();
        }
    }
    history.set_retention(&who, HistoryRetention::Hour).unwrap();
    project.save_as(file).unwrap();
    history.save(file).unwrap();
}
fn files(file: &Path, output: &Path) {
    let tmp = tempfile::tempdir().unwrap();
    let saved = tmp.path().join("test.bae");
    let start = Instant::now();
    let mut p = Project::open(file).unwrap();
    let load = start.elapsed();
    let start = Instant::now();
    p.save_as(&saved).unwrap();
    let save = start.elapsed();
    let start = Instant::now();
    let report = bae_sync::size::measure(file).unwrap();
    let report = serde_json::to_string_pretty(&report).unwrap();
    let measure = start.elapsed();
    std::fs::write(output, &report).unwrap();
    let cut = tmp.path().join("cut.bae");
    std::fs::copy(file, &cut).unwrap();
    let start = Instant::now();
    assert!(bae_sync::history::compact_file(&cut, i64::MAX / 2).unwrap());
    let compact = start.elapsed();
    let q = Project::open(&cut).unwrap();
    assert_eq!(common::fingerprint(&p.stage), common::fingerprint(&q.stage));
    let old = History::load(file).unwrap();
    let history = History::load(&cut).unwrap();
    let mut restore = Duration::ZERO;
    let points = history.checkpoints(&Line::Main);
    assert_eq!(points.len(), 6);
    for point in points {
        let start = Instant::now();
        let past = history.view(&q.stage, &point.id).unwrap();
        restore += start.elapsed();
        assert_eq!(
            common::fingerprint(past.stage()),
            common::fingerprint(old.view(&p.stage, &point.id).unwrap().stage())
        );
    }
    println!(
        "files open_us={} save_us={} size_us={} compact_us={} restore_us={}",
        load.as_micros(),
        save.as_micros(),
        measure.as_micros(),
        compact.as_micros(),
        restore.as_micros()
    );
}

mod segments {
    use super::*;
    use bae_model::loro::{ExportMode, LoroDoc};
    use bae_sync::{
        DirConfig, DirTransport, DocKey, DocSet, MemDocs, MemoryTransport, Message, SyncError,
        Transport,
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
        for i in 0..384 {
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

    pub fn bench() {
        let original = edits();
        let start = Instant::now();
        let mut total_packets = 0;
        {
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
            for _ in 0..768 {
                link.1 = 0;
                let outcome = sender.pump(&mut data, &mut link).unwrap();
                assert!(outcome.errors.is_empty(), "{:?}", outcome.errors);
                let mut count = 0;
                while let Some(msg) = b.recv().unwrap() {
                    let bytes = msg.encode();
                    assert!(bytes.len() <= LIMIT);
                    if let Message::Updates { version, data, .. } = Message::decode(&bytes).unwrap()
                    {
                        assert!(!copy.oplog_vv().includes_vv(&version));
                        copy.import(&data).unwrap();
                        assert_eq!(copy.oplog_vv(), version);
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
            total_packets += packets;
        }
        let packets = start.elapsed();
        let tmp = tempfile::tempdir().unwrap();
        let config = DirConfig {
            poll_interval: Duration::ZERO,
            watch: false,
            record_limit: LIMIT,
            ..DirConfig::default()
        };
        let mut dir = DirTransport::open(tmp.path(), client("writer"), config).unwrap();
        let start = Instant::now();
        assert!(dir.send_snapshot_of(&key(), &original));
        let repair = start.elapsed();
        assert!(dir.stats().records_written > 1);
        assert!(dir.notes().not_written.is_empty());
        dir.close().unwrap();
        println!(
            "segments count={} segments_us={} repair_us={}",
            total_packets,
            packets.as_micros(),
            repair.as_micros()
        );
    }
}

fn main() {
    let file = std::env::args().nth(1).unwrap();
    if std::env::args().nth(2).is_none() {
        sample(Path::new(&file));
        return;
    }
    let report = std::env::args().nth(2).unwrap();
    files(Path::new(&file), Path::new(&report));
    exchange(10_000);
    segments::bench();
}
