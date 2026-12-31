#[path = "../tests/common/mod.rs"]
mod common;
use bae_model::loro::{ExportMode, LoroDoc, LoroValue, VersionVector};
use bae_model::{Op, PrimType, Specifier, Stage, Value};
use bae_sync::{
    ClientId, DocKey, DocSet, HubLimits, HubTransport, MemDocs, Message, SessionConfig, SyncError,
    SyncSession, Transport,
};
use common::{READ, WRITE, author, config, connect, fingerprint, p, start, url};
use std::{
    env, fs,
    process::Command,
    time::{Duration, Instant},
};

fn session(id: &str) -> SyncSession {
    SyncSession::new(SessionConfig::new(ClientId::new(id).unwrap()))
}
fn root() -> DocKey {
    DocKey::parse("root").unwrap()
}

struct Reader(HubTransport, usize, Option<VersionVector>);
impl Transport for Reader {
    fn send(&mut self, msg: Message) -> Result<(), SyncError> {
        self.0.send(msg)
    }
    fn recv(&mut self) -> Result<Option<Message>, SyncError> {
        let msg = self.0.recv()?;
        if let Some(Message::Updates { version, .. }) = &msg {
            self.1 += 1;
            self.2 = Some(version.clone());
        }
        Ok(msg)
    }
}
fn read(args: &[String]) {
    let limits = HubLimits {
        max_incoming: 4096,
        ..Default::default()
    };
    let mut link = Reader(
        HubTransport::connect_with(&args[2], Some(READ), Duration::from_secs(30), limits).unwrap(),
        0,
        None,
    );
    let mut reader = session("legacy");
    reader.config_mut().max_messages_per_pump = 1;
    reader.config_mut().send_data = false;
    let expected = VersionVector::decode(&fs::read(&args[3]).unwrap()).unwrap();
    let mut copy = Stage::new();
    let begin = Instant::now();
    loop {
        let out = reader.pump(&mut copy, &mut link).unwrap();
        assert!(out.errors.is_empty(), "{:?}", out.errors);
        if let Some(v) = link.2.take() {
            assert_eq!(copy.version(&root()).unwrap(), v);
            if v == expected {
                break;
            }
        }
        assert!(begin.elapsed() < Duration::from_secs(30));
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(link.1 > 1);
    assert_eq!(fingerprint(&copy), fs::read_to_string(&args[4]).unwrap());
    println!(
        "receiver={} updates={} all 400 layers and attributes match",
        env!("CARGO_PKG_VERSION"),
        link.1
    );
}
fn serve(args: &[String]) {
    let tmp = tempfile::tempdir().unwrap();
    let hub = start(config(tmp.path()));
    let mut stage = Stage::new();
    stage
        .transact(&author("writer"), "paste", |tx| {
            for i in 0..400 {
                let path = p(&format!("/item{i}"));
                tx.apply(Op::CreatePrim {
                    path: path.clone(),
                    specifier: Specifier::Def,
                    prim_type: Some(PrimType::new("Layer")),
                    index: None,
                })?;
                tx.apply(Op::SetValue {
                    path,
                    attr: "note".into(),
                    value: Some(Value::String(format!("item {i}, data {}", i * 2017))),
                })?;
            }
            Ok::<_, bae_model::ModelError>(())
        })
        .unwrap();
    let mut link = connect(hub.local_addr(), "film", Some(WRITE)).unwrap();
    let mut writer = session("writer");
    let begin = Instant::now();
    while !writer.unsynced(&stage).is_empty() || writer.stats().bytes_sent == 0 {
        assert!(begin.elapsed() < Duration::from_secs(30));
        let out = writer.pump(&mut stage, &mut link).unwrap();
        assert!(out.errors.is_empty(), "{:?}", out.errors);
        std::thread::sleep(Duration::from_millis(1));
    }
    let vv = tmp.path().join("expected.vv");
    let expected = tmp.path().join("content.txt");
    fs::write(&vv, stage.version(&root()).unwrap().encode()).unwrap();
    fs::write(&expected, fingerprint(&stage)).unwrap();
    for binary in &args[2..] {
        assert!(
            Command::new(binary)
                .arg("read")
                .arg(url(hub.local_addr(), "film"))
                .arg(&vv)
                .arg(&expected)
                .status()
                .unwrap()
                .success()
        );
    }
    drop(link);
    hub.shutdown();
}
struct Sink {
    at: Instant,
    hello: Option<Message>,
    first: Option<Duration>,
    sent: usize,
}
impl Transport for Sink {
    fn send(&mut self, msg: Message) -> Result<(), SyncError> {
        if let Message::Updates { data, .. } = msg {
            self.first.get_or_insert_with(|| self.at.elapsed());
            self.sent += data.len();
        }
        Ok(())
    }
    fn recv(&mut self) -> Result<Option<Message>, SyncError> {
        Ok(self.hello.take())
    }
    fn max_message_size(&self) -> Option<usize> {
        Some(256 << 20)
    }
    fn backlog(&self) -> usize {
        self.sent
    }
}
fn bench() {
    let mut data = MemDocs::new();
    data.load(
        root(),
        &LoroDoc::new().export(ExportMode::Snapshot).unwrap(),
    )
    .unwrap();
    let doc = data.get(&root()).unwrap();
    let mut x = 1234567u64;
    for i in 0..100 {
        let mut bytes = vec![0u8; 4 << 20];
        for u in bytes.chunks_exact_mut(8) {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            u.copy_from_slice(&x.to_le_bytes());
        }
        doc.get_map("m")
            .insert(&format!("value{i}"), LoroValue::Binary(bytes.into()))
            .unwrap();
        doc.commit();
    }
    let mut sender = session("writer");
    sender.config_mut().max_backlog = Some(1);
    let mut sink = Sink {
        at: Instant::now(),
        hello: Some(Message::hello(ClientId::new("reader").unwrap(), vec![])),
        first: None,
        sent: 0,
    };
    sink.at = Instant::now();
    let out = sender.pump(&mut data, &mut sink).unwrap();
    let elapsed = sink.at.elapsed();
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    println!(
        "400 MiB release 256 MiB cap, first send {:?}, pump {:?}, first payload {} bytes",
        sink.first, elapsed, sink.sent
    );
    assert!(sink.sent > 0 && sink.sent <= 256 << 20);
    assert!(!sender.unsynced(&data).is_empty());
}
fn main() {
    let args: Vec<_> = env::args().collect();
    match args[1].as_str() {
        "bench" => bench(),
        "read" => read(&args),
        "serve" => serve(&args),
        _ => panic!(),
    }
}
