#[path = "../tests/common/mod.rs"]
mod common;
use bae_model::{
    Op, PrimType, Specifier, Stage, Value,
    loro::{ExportMode, VersionVector},
};
use bae_sync::{
    ClientId, DirConfig, DirTransport, DocKey, DocSet, HubTransport, SessionConfig, SyncSession,
    Transport,
};
use common::{READ, WRITE, author, config, connect, fingerprint, p, start, url};
use std::{
    fs,
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

fn root() -> DocKey {
    DocKey::parse("root").unwrap()
}
fn client(id: &str) -> ClientId {
    ClientId::new(id).unwrap()
}
fn folder() -> DirConfig {
    DirConfig {
        watch: false,
        poll_interval: Duration::ZERO,
        ..Default::default()
    }
}
fn pump(stage: &mut Stage, link: &mut dyn Transport, id: &str, expected: Option<VersionVector>) {
    let mut cfg = SessionConfig::new(client(id));
    cfg.send_data = expected.is_none();
    cfg.min_send_interval = Duration::ZERO;
    let mut session = SyncSession::new(cfg);
    let at = Instant::now();
    loop {
        let out = session.pump(stage, link).unwrap();
        assert!(out.errors.is_empty(), "{:?}", out.errors);
        if match &expected {
            Some(v) => stage.version(&root()).as_ref() == Some(v),
            None => session.stats().bytes_sent > 0 && session.unsynced(stage).is_empty(),
        } {
            break;
        }
        assert!(
            at.elapsed() < Duration::from_secs(30),
            "{id}: status {:?}",
            session.stats()
        );
        std::thread::sleep(Duration::from_millis(4));
    }
}
fn read(args: &[String]) {
    let dir = Path::new(&args[3]);
    let mut copy = Stage::new();
    if args[4] == "day" {
        copy.import(&root(), &fs::read(dir.join("ack.bin")).unwrap())
            .unwrap();
    }
    let vv = VersionVector::decode(&fs::read(dir.join("tip.vv")).unwrap()).unwrap();
    if args[2] == "folder" {
        let mut link =
            DirTransport::open_read_only(dir.join("shared"), client("guest"), folder()).unwrap();
        pump(&mut copy, &mut link, "guest", Some(vv));
    } else {
        let mut link = HubTransport::connect_with(
            &args[2],
            Some(READ),
            Duration::from_secs(30),
            Default::default(),
        )
        .unwrap();
        pump(&mut copy, &mut link, "guest", Some(vv));
    }
    assert_eq!(
        fingerprint(&copy),
        fs::read_to_string(dir.join("content")).unwrap()
    );
    println!(
        "PASS {} {} {} versions and every item match",
        env!("CARGO_PKG_VERSION"),
        if args[2] == "folder" { "folder" } else { "hub" },
        args[4]
    );
}
fn serve(args: &[String]) {
    let dir = tempfile::tempdir().unwrap();
    let tmp = dir.path();
    let shared = tmp.join("shared");
    fs::create_dir(&shared).unwrap();
    let hub = start(config(tmp));
    let mut original = Stage::new();
    let mut source = Stage::new();
    let mut floor = None;
    for batch in 0..4 {
        original
            .document(&root())
            .unwrap()
            .set_next_commit_timestamp(2_000_000_000 + batch * 43200);
        original
            .transact(&author("owner"), "edit", |tx| {
                for n in 0..30 {
                    let i = batch * 30 + n;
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
                        value: Some(Value::String(format!("value {i}"))),
                    })?;
                }
                Ok::<_, bae_model::ModelError>(())
            })
            .unwrap();
        if batch == 1 {
            fs::write(
                tmp.join("ack.bin"),
                original.export_snapshot(&root()).unwrap(),
            )
            .unwrap();
            floor = Some(original.document(&root()).unwrap().oplog_frontiers());
        }
    }
    let doc = original.document(&root()).unwrap();
    let bytes = doc
        .export(ExportMode::shallow_snapshot(&floor.unwrap()))
        .unwrap();
    source.import(&root(), &bytes).unwrap();
    assert!(source.document(&root()).unwrap().is_shallow());
    assert_eq!(fingerprint(&source), fingerprint(&original));
    fs::write(tmp.join("tip.vv"), doc.oplog_vv().encode()).unwrap();
    fs::write(tmp.join("content"), fingerprint(&original)).unwrap();
    let mut hub_link = connect(hub.local_addr(), "film", Some(WRITE)).unwrap();
    pump(&mut source, &mut hub_link, "owner", None);
    let mut link = DirTransport::open(&shared, client("owner"), folder()).unwrap();
    pump(&mut source, &mut link, "owner", None);
    assert!(link.notes().not_written.is_empty());
    let mut passed = true;
    for exe in &args[2..] {
        for protocol in [url(hub.local_addr(), "film"), "folder".to_owned()] {
            for state in ["empty", "day"] {
                println!(
                    "START {} {state}",
                    if protocol == "folder" {
                        "folder"
                    } else {
                        "hub"
                    }
                );
                passed &= Command::new(exe)
                    .arg("read")
                    .arg(&protocol)
                    .arg(tmp)
                    .arg(state)
                    .status()
                    .unwrap()
                    .success();
            }
        }
    }
    drop(hub_link);
    hub.shutdown();
    assert!(passed);
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    if args[1] == "read" {
        read(&args)
    } else {
        serve(&args)
    }
}
