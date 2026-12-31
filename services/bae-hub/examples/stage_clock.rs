#[path = "../tests/common/mod.rs"]
mod common;
use bae_model::{Keyframe, Op, PrimType, Specifier, Stage, Time, Value, loro::VersionVector};
use bae_sync::{
    ClientId, DirConfig, DirTransport, DocKey, DocSet, Message, SessionConfig, SyncError,
    SyncSession, ThreadedTransport, Transport,
};
use common::{READ, Rng, WRITE, author, config, connect, p, start};
use std::{
    env, fs,
    path::Path,
    process::Command,
    sync::Arc,
    time::{Duration, Instant},
};

fn key() -> DocKey {
    DocKey::parse("root").unwrap()
}
fn id(s: &str) -> ClientId {
    ClientId::new(s).unwrap()
}
fn session(s: &str) -> SyncSession {
    let mut c = SessionConfig::new(id(s));
    c.send_data = s == "writer";
    c.import_budget = Some(Duration::from_millis(8));
    let mut sender = SyncSession::new(c);
    sender.export_in_background(Arc::new(|| {}));
    sender
}
fn peak() -> u64 {
    fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find(|l| l.starts_with("VmHWM:"))
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap()
}
fn frame(i: i64) -> Time {
    Time::from_flicks(i * (Time::FLICKS_PER_SECOND / 25))
}
fn path(i: usize) -> bae_model::PrimPath {
    p(&format!("/item{i}"))
}
fn fixture(mb: usize) -> Stage {
    let mut stage = Stage::new();
    let mut rng = Rng::new(117);
    let me = author("writer");
    for i in 0..mb {
        let path = path(i);
        stage
            .transact(&me, "keys", |tx| {
                tx.apply(Op::CreatePrim {
                    path: path.clone(),
                    specifier: Specifier::Def,
                    prim_type: Some(PrimType::new("Layer")),
                    index: None,
                })?;
                for k in 0..16 {
                    let mut bytes = vec![b'0'; 65536];
                    for chunk in bytes.as_chunks_mut::<16>().0 {
                        let n = rng.next().to_le_bytes();
                        for j in 0..8 {
                            chunk[2 * j] = b'0' + n[j] % 10;
                        }
                        for j in (1..16).step_by(2) {
                            chunk[j] = b',';
                        }
                    }
                    bytes[0] = b'[';
                    bytes[1] = b' ';
                    bytes[65535] = b']';
                    tx.apply(Op::SetKeyframe {
                        path: path.clone(),
                        attr: "pathData".into(),
                        time: frame(k),
                        keyframe: Keyframe::linear(Value::String(
                            String::from_utf8(bytes).unwrap(),
                        )),
                    })?;
                }
                Ok::<_, bae_model::ModelError>(())
            })
            .unwrap();
        stage.clear_undo();
        if i == 127 {
            let bytes = stage.export_updates(&key(), &Default::default()).unwrap();
            fs::write(env::var("PREFIX").unwrap(), &bytes).unwrap();
            println!("RESULT prefix_bytes={}", bytes.len());
        }
    }
    stage
}
fn digest(stage: &Stage, mb: usize) -> String {
    let mut h = blake3::Hasher::new();
    for i in 0..mb {
        let keys = &stage
            .prim(&path(i))
            .unwrap()
            .attr("pathData")
            .unwrap()
            .keyframes;
        assert_eq!(keys.len(), 16);
        for k in 0..16 {
            let Value::String(s) = &keys[&frame(k)].value else {
                panic!()
            };
            assert_eq!(s.len(), 65536);
            h.update(s.as_bytes());
        }
    }
    h.finalize().to_string()
}
fn pump(
    s: &mut SyncSession,
    stage: &mut Stage,
    t: &mut ThreadedTransport,
    until: impl Fn(&SyncSession, &Stage) -> bool,
) -> Duration {
    let mut worst = Duration::ZERO;
    let start = Instant::now();
    loop {
        let at = Instant::now();
        let out = s.pump(stage, t).unwrap();
        assert!(out.errors.is_empty(), "{:?}", out.errors);
        drop(out);
        worst = worst.max(at.elapsed());
        if until(s, stage) {
            return worst;
        }
        assert!(
            start.elapsed() < Duration::from_secs(420),
            "stats {:?}",
            s.stats()
        );
        if !s.is_importing() {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}
fn dir(folder: &Path, who: &str, parts: bool) -> DirTransport {
    let mut cfg = DirConfig {
        poll_interval: Duration::from_millis(100),
        watch: false,
        ..DirConfig::default()
    };
    if parts {
        cfg.record_limit = 8 << 20;
    }
    DirTransport::open(folder, id(who), cfg).unwrap()
}
fn client(role: &str, mode: &str, mb: usize, d: &Path, addr: &str) {
    let vv = d.join("vv");
    let hash = d.join("digest");
    let mut s = session(role);
    let mut stage = Stage::new();
    if role == "writer" {
        stage = fixture(mb);
        fs::write(&vv, stage.version(&key()).unwrap().encode()).unwrap();
        fs::write(&hash, digest(&stage, mb)).unwrap();
    }
    let parts = mode == "parts";
    if role == "writer" && mode != "hub" {
        let mut t = dir(d, role, parts);
        let source = stage.document(&key()).unwrap();
        let at = Instant::now();
        let handled = t.send_snapshot_of(&key(), &source);
        assert_eq!(handled, parts);
        if !handled {
            let (data, version) = bae_model::export_in_steps(&source).unwrap();
            t.send(Message::Snapshot {
                doc: key(),
                version,
                data,
            })
            .unwrap();
        }
        let elapsed = at.elapsed();
        assert!(t.notes().not_written.is_empty(), "{:?}", t.notes());
        println!(
            "RESULT mode={mode} mb={mb} role={role} elapsed={elapsed:?} peakKiB={} records={} log_bytes={}",
            peak(),
            t.stats().records_written,
            fs::metadata(t.log_path(&key())).unwrap().len()
        );
        t.close().unwrap();
        return;
    }
    let expected = VersionVector::decode(&fs::read(vv).unwrap()).unwrap();
    if role == "partial" {
        let part = fs::read(env::var("PREFIX").unwrap()).unwrap();
        stage
            .import_updates(&bae_model::SublayerId::root(), &part)
            .unwrap();
        assert!(!stage.version(&key()).unwrap().includes_vv(&expected));
    }
    let at = Instant::now();
    let mut t = if mode == "hub" {
        connect(
            addr.parse().unwrap(),
            "film",
            Some(if role == "writer" { WRITE } else { READ }),
        )
        .unwrap()
    } else {
        ThreadedTransport::spawn(dir(d, role, parts), Duration::from_millis(1), || {})
    };
    let worst = if role == "writer" {
        pump(&mut s, &mut stage, &mut t, |s, st| {
            s.stats().bytes_sent > 0 && s.unsynced(st).is_empty()
        })
    } else {
        pump(&mut s, &mut stage, &mut t, |s, st| {
            st.version(&key()).unwrap().includes_vv(&expected)
                || (role == "reader"
                    && at.elapsed() > Duration::from_secs(30)
                    && s.stats().bytes_received == 0
                    && s.remote_versions()
                        .and_then(|v| v.get(&key()))
                        .is_some_and(|v| v.includes_vv(&expected)))
        })
    };
    let received = at.elapsed();
    t.close().unwrap();
    let closed = at.elapsed();
    if role == "reader" && s.stats().bytes_received == 0 {
        assert!(!stage.version(&key()).unwrap().includes_vv(&expected));
        println!("RESULT role=reader announced_all=true received=0 after={closed:?} blocked=true");
        return;
    }
    assert_eq!(digest(&stage, mb), fs::read_to_string(hash).unwrap());
    println!(
        "RESULT mode={mode} mb={mb} role={role} caught_up={received:?} closed={closed:?} peakKiB={} worst_pump={worst:?} sent={} received={} verified=true",
        peak(),
        s.stats().bytes_sent,
        s.stats().bytes_received
    );
}
struct Sink(Option<Message>, usize);
impl Transport for Sink {
    fn send(&mut self, m: Message) -> Result<(), SyncError> {
        if matches!(m, Message::Updates { .. }) {
            self.1 += 1;
        }
        Ok(())
    }
    fn recv(&mut self) -> Result<Option<Message>, SyncError> {
        Ok(self.0.take())
    }
}
fn drag() {
    let mut data = Stage::new();
    let me = author("editor");
    data.transact(&me, "create", |tx| {
        tx.apply(Op::CreatePrim {
            path: path(0),
            specifier: Specifier::Def,
            prim_type: Some(PrimType::new("Layer")),
            index: None,
        })
    })
    .unwrap();
    let mut s = session("writer");
    let mut t = Sink(Some(Message::hello(id("hub"), vec![])), 0);
    s.pump(&mut data, &mut t).unwrap();
    let mut samples = Vec::new();
    for i in 0..5500 {
        data.transact(&me, "drag", |tx| {
            tx.apply(Op::SetValue {
                path: path(0),
                attr: "transform:position".into(),
                value: Some(Value::Vec2([i as f64, 3.0])),
            })
        })
        .unwrap();
        let at = Instant::now();
        let o = s.pump(&mut data, &mut t).unwrap();
        if i >= 500 {
            samples.push(at.elapsed().as_nanos() as u64);
        }
        assert!(o.errors.is_empty());
    }
    assert_eq!(t.1, 5501);
    samples.sort();
    println!(
        "RESULT drag={} avg_ns={} median_ns={} p95_ns={}",
        env!("CARGO_PKG_VERSION"),
        samples.iter().sum::<u64>() / 5000,
        samples[2500],
        samples[4750]
    );
}
fn main() {
    let args: Vec<_> = env::args().collect();
    if args[1] == "drag" {
        return drag();
    }
    let mode = &args[1];
    let mb: usize = args[2].parse().unwrap();
    if args.len() > 3 {
        return client(&args[3], mode, mb, Path::new(&args[4]), &args[5]);
    }
    let d = tempfile::tempdir().unwrap();
    let hub = (mode == "hub").then(|| start(config(d.path())));
    let addr = hub
        .as_ref()
        .map(|h| h.local_addr().to_string())
        .unwrap_or_default();
    for role in ["writer", "reader"] {
        let status = Command::new(env::current_exe().unwrap())
            .args([mode.as_str(), &args[2], role])
            .arg(d.path())
            .arg(&addr)
            .status()
            .unwrap();
        assert!(status.success(), "{role} {status}");
    }
    if let Some(hub) = hub {
        println!("RESULT mode=hub mb={mb} server_peakKiB={}", peak());
        hub.shutdown();
    }
}
