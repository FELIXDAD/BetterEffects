use bae_model::loro::{ExportMode, LoroDoc, LoroValue};
use bae_sync::{
    ClientId, DocKey, MemDocs, Message, SessionConfig, SyncError, SyncSession, Transport,
};
use std::time::{Duration, Instant};
fn session(id: &str) -> SyncSession {
    SyncSession::new(SessionConfig::new(ClientId::new(id).unwrap()))
}
fn root() -> DocKey {
    DocKey::parse("root").unwrap()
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
        for u in bytes.as_chunks_mut::<8>().0 {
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
    let (wake, ready) = std::sync::mpsc::channel();
    sender.export_in_background(std::sync::Arc::new(move || wake.send(()).unwrap()));
    sink.at = Instant::now();
    let out = sender.pump(&mut data, &mut sink).unwrap();
    let elapsed = sink.at.elapsed();
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    assert_eq!(sink.sent, 0);
    let doc = data.get(&root()).unwrap();
    let mut slowest = Duration::ZERO;
    let mut edits = 0;
    while let Err(std::sync::mpsc::RecvTimeoutError::Timeout) =
        ready.recv_timeout(Duration::from_millis(10))
    {
        let at = Instant::now();
        doc.get_map("m").insert("progress", edits).unwrap();
        doc.commit();
        slowest = slowest.max(at.elapsed());
        edits += 1;
        assert!(edits < 2000);
    }
    let at = Instant::now();
    let out = sender.pump(&mut data, &mut sink).unwrap();
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    println!(
        "handoff {:?}, edited {} times during export, max edit {:?}",
        at.elapsed(),
        edits,
        slowest
    );
    println!(
        "400 MiB release 256 MiB cap, first send {:?}, pump {:?}, first payload {} bytes",
        sink.first, elapsed, sink.sent
    );
    assert!(sink.sent > 0 && sink.sent <= 8 << 20);
    assert!(!sender.unsynced(&data).is_empty());
}

fn main() {
    bench()
}
