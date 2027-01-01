//! Same client binary for both service builds, on one private runner.
use bae_model::Project;
use bae_sync::{
    ClientId, DocSet, HubTransport, MemDocs, SessionConfig, SyncSession, ThreadedTransport,
};
use std::io::{self, Write};
use std::time::{Duration, Instant};

fn link(name: &str) -> (SyncSession, ThreadedTransport) {
    let url = format!(
        "ws://{}/projects/film",
        std::env::var("BAE_HUB_LISTEN").unwrap()
    );
    let token = std::env::var("BAE_HUB_TOKEN").unwrap();
    let socket =
        HubTransport::connect(&url, Some(&token), Duration::from_secs(60)).expect("handshake");
    let transport = ThreadedTransport::spawn(socket, Duration::from_millis(1), || {});
    let mut config = SessionConfig::new(ClientId::new(name).unwrap());
    config.receive_bytes_per_pump = 4 << 20;
    (SyncSession::new(config), transport)
}

fn main() {
    let mut source = Project::open(std::env::var_os("SEED").unwrap())
        .expect("open fixture")
        .stage;
    let want: Vec<_> = source
        .doc_keys()
        .into_iter()
        .map(|doc| {
            let version = source.version(&doc).unwrap();
            (doc, version)
        })
        .filter(|(_, version)| !version.is_empty())
        .collect();
    assert!(!want.is_empty());
    let mut destination = MemDocs::new();
    println!("READY");
    io::stdout().flush().unwrap();
    let mut control = String::new();
    io::stdin().read_line(&mut control).unwrap();
    let start = Instant::now();
    let (mut sending, mut sender) = link("source");
    let (mut receiving, mut receiver) = link("target");
    loop {
        let a = sending.pump(&mut source, &mut sender).expect("upload");
        let b = receiving
            .pump(&mut destination, &mut receiver)
            .expect("download");
        assert!(
            a.errors.is_empty() && b.errors.is_empty(),
            "unexpected sync error"
        );
        if want
            .iter()
            .all(|(doc, v)| destination.version(doc).is_some_and(|got| &got == v))
        {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(900),
            "transfer timeout"
        );
        if a.received + a.sent + b.received + b.sent == 0 {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    let elapsed = start.elapsed().as_micros();
    let rx = receiving.stats().bytes_received;
    let tx = sending.stats().bytes_sent;
    assert!(tx > 1 << 30 && rx > 1 << 30, "incomplete transfer");
    println!("DONE {elapsed} {tx} {rx} {}", want.len());
    io::stdout().flush().unwrap();
    io::stdin().read_line(&mut control).unwrap();
}
