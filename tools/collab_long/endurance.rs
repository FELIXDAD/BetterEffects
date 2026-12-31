//! Temporary collaboration acceptance test; each case runs in a fresh process.
use super::*;
use bae_model::{
    BezierPath, Command, Keyframe, PrimPath, PrimTree, Time, Value,
    commands::{SetKey, SetKeyParams},
};
use bae_sync::{AutoSnapshots, ProjectVersion, Retention, endurance_net as net};
use serde_json::{Value as J, json};
use std::process::{Child, Command as Process};
use std::sync::atomic::Ordering::SeqCst;
use std::time::Duration;
const T: i64 = 28224000;
const TOKEN: &str = "test-token-only-0123456789";
fn full() -> bool {
    std::env::var_os("LONG").is_some()
}
fn hub() -> bool {
    std::env::var_os("HUB").is_some()
}
fn run(d: &mut Document, id: &str, args: J) -> J {
    d.commands
        .execute(&mut d.project.stage, &d.author, id, args)
        .unwrap_or_else(|e| panic!("{id}: {e:?}"))
        .output
}
fn blank(i: usize) -> Document {
    let mut d = Document::new(None);
    d.author = AuthorId::new(&format!("user:artist{i}")).unwrap();
    bae_motion::register_commands(&mut d.commands);
    bae_motion::effect::register_effect_commands(&mut d.commands, Default::default());
    d
}
fn comp(d: &mut Document) -> J {
    run(
        d,
        "comp.create",
        json!({"width":1920,"height":1080,"fps":25,"duration":1500*T}),
    )["path"]
        .clone()
}
fn solid(d: &mut Document) -> J {
    let c = comp(d);
    run(d, "layer.create", json!({"comp":c,"kind":"solid"}))["path"].clone()
}
fn make(d: &mut Document, path: &str, typ: &str) {
    run(d, "prim.create", json!({"path":path,"prim_type":typ}));
}
fn set(d: &mut Document, path: &str, attr: &str, value: Value) {
    run(
        d,
        "attr.set",
        json!({"path":path,"attr":attr,"value":value}),
    );
}
fn effect(d: &mut Document, l: &J, name: &str) -> PrimPath {
    let dir = format!(
        "{}/{}",
        l.as_str().unwrap(),
        bae_motion::effect::EFFECTS_FOLDER
    );
    let fx = format!("{dir}/FX");
    make(d, &dir, "Folder");
    make(d, &fx, "Effect");
    set(d, &fx, "match_name", Value::String(name.into()));
    fx.parse().unwrap()
}
fn stroke(d: &mut Document, l: &J, i: usize) {
    let points = (0..256).map(|p| xy(i * 256 + p)).collect::<Vec<_>>();
    run(
        d,
        "roto.stroke",
        json!({"layer":l,"time":0,"points":points,"radius":10,"background":false,"refine":false}),
    );
}
fn replay(d: &mut Document) {
    d.project.stage.undo(&d.author).expect("undo");
    d.project.stage.redo(&d.author).expect("redo");
}
fn xy(i: usize) -> [f64; 2] {
    let f = i as f64;
    [
        960. + 490. * (f * 0.0061).sin(),
        540. + 400. * (f * 0.0058).cos(),
    ]
}
fn camera(d: &mut Document, fx: &PrimPath, iteration: u32) {
    use bae_motion::camera_track::*;
    let mut seed = 0x9aca5d9au32 + iteration;
    let mut rand = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32
    };
    let sol = Solution {
        settings: Settings::read(d.stage(), fx),
        size: [1920, 1080],
        error: 0.1,
        kept: None,
        method: Default::default(),
        frames: (0..if full() { 600 } else { 8 })
            .map(|i| Frame {
                time: Time(i * T),
                layer_from_comp: [1., 0., 0., 1., 0., 0.],
                camera: Pose::new(900.),
                samples: (0..if full() { 1200u32 } else { 10u32 })
                    .map(|id| Sample {
                        id,
                        pixel: [
                            50. + (id % 40) as f32 * 40. + i as f32 * 0.1 + rand(),
                            50. + (id / 40) as f32 * 30. + rand(),
                        ],
                    })
                    .collect(),
            })
            .collect(),
        points: (0..if full() { 1200u32 } else { 10u32 })
            .map(|id| {
                (
                    id,
                    Landmark {
                        world: [id as f64, 1., 2.],
                        error: 0.1,
                    },
                )
            })
            .collect(),
    };
    let p = Recording::prepare(d.stage(), fx, &sol).unwrap();
    d.project
        .stage
        .transact(&d.author, "record", |tx| Record.run(tx, p))
        .unwrap();
}
fn paste(d: &mut Document) -> Vec<PrimPath> {
    let l = solid(d);
    let lp: PrimPath = l.as_str().unwrap().parse().unwrap();
    let proto = bae_motion::copy_layers(d.stage(), &[lp], Time::ZERO).remove(0);
    let layers: Vec<_> = (0..if full() { 1000 } else { 10 })
        .map(|i| {
            let mut v = proto.clone();
            let name = format!("Tile_{i}");
            v.path = v.path.parent().unwrap().child(&name).unwrap();
            v.tree.name = name.clone();
            v.tree.spec.attrs.insert(
                "name".into(),
                bae_model::AttrSpec::with_value(Value::String(name)),
            );
            v
        })
        .collect();
    let comp = comp(d);
    let output = run(d, "layer.paste", json!({"comp":comp,"layers":layers}));
    serde_json::from_value(output["paths"].clone()).unwrap()
}

fn mem(key: &str) -> u64 {
    fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find(|x| x.starts_with(key))
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap()
}
fn compare(a: &Stage, b: &Stage) {
    assert!(
        a.sublayers()
            .map(|s| s.id())
            .eq(b.sublayers().map(|s| s.id())),
        "different stack"
    );
    let mut paths = 0;
    let mut keys = 0;
    for l in a.sublayers() {
        let r = b.sublayer(l.id()).unwrap();
        assert_eq!(l.paths().count(), r.paths().count());
        assert_eq!(l.children(&PrimPath::root()), r.children(&PrimPath::root()));
        for p in l.paths() {
            assert!(l.spec(p) == r.spec(p), "different spec at {p}");
            assert!(
                l.children(p) == r.children(p),
                "different child order at {p}"
            );
            paths += 1;
            keys += l
                .spec(p)
                .unwrap()
                .attrs
                .iter()
                .map(|(_, a)| a.keyframes.len())
                .sum::<usize>();
        }
    }
    println!("COMPARE paths={paths} keys={keys}");
}
struct Room {
    docs: Vec<Document>,
    addr: String,
    file: PathBuf,
    _server: Option<bae_hub::RunningHub>,
    _tmp: tempfile::TempDir,
    peak: Duration,
    join_peak: Duration,
    sender_peak: Duration,
    wall: Instant,
}
impl Room {
    fn new(n: usize) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let mut address = String::new();
        let file = tmp.path().join("film.bae");
        let mut docs = (0..n).map(blank).collect::<Vec<_>>();
        let server = if hub() {
            let mut config = bae_hub::HubConfig::new(tmp.path());
            config.listen = "127.0.0.1:0".parse().unwrap();
            config.tokens = vec![bae_hub::TokenConfig {
                name: "team".into(),
                token: TOKEN.into(),
                access: bae_hub::Access::Write,
                projects: None,
            }];
            let h = bae_hub::start(config).unwrap();
            address = h.local_addr().to_string();
            Some(h)
        } else {
            Project::new().save_as(&file).unwrap();
            for d in &mut docs {
                d.open(&file).unwrap();
            }
            None
        };
        Self {
            docs,
            addr: address,
            file,
            _server: server,
            _tmp: tmp,
            peak: Duration::ZERO,
            join_peak: Duration::ZERO,
            sender_peak: Duration::ZERO,
            wall: Instant::now(),
        }
    }
    fn start(&mut self, i: usize) {
        let t = Instant::now();
        let client = ClientId::new(&format!("artist{i}")).unwrap();
        let d = &mut self.docs[i];
        if hub() {
            if i == 0 {
                d.share_hub(
                    &self.addr,
                    "film",
                    Some(TOKEN.to_owned()),
                    client,
                    Arc::new(|| {}),
                )
            } else {
                d.join_hub(
                    &self.addr,
                    "film",
                    Some(TOKEN.to_owned()),
                    client,
                    Arc::new(|| {}),
                )
            }
        } else {
            d.share(client, Arc::new(|| {})).unwrap();
        }
        if i == 0 {
            self.sender_peak = t.elapsed();
        }
        if i == 1 {
            self.join_peak = t.elapsed();
        }
    }
    fn pump(&mut self) {
        for (i, d) in self.docs.iter_mut().enumerate() {
            let t = Instant::now();
            d.poll_closing_links();
            if let Some(got) = d.pump_sync() {
                assert!(
                    got.outcome.errors.is_empty(),
                    "artist{i}: {:?}",
                    got.outcome.errors
                );
            }
            let dt = t.elapsed();
            self.peak = self.peak.max(dt);
            if i == 0 {
                self.sender_peak = self.sender_peak.max(dt);
            }
            if i == 1 {
                self.join_peak = self.join_peak.max(dt);
            }
        }
        std::thread::sleep(Duration::from_millis(12));
    }
    fn equal(&self) -> bool {
        let a = &self.docs[0];
        let head = ProjectVersion::current(a.stage());
        let versions = a.versions.lock().history.version();
        self.docs.iter().all(|d| {
            d.sharing()
                .and_then(|s| s.connection())
                .is_some_and(|c| c.is_online())
                && ProjectVersion::current(d.stage()) == head
                && d.versions.lock().history.version() == versions
        })
    }
    fn settle(&mut self, cuts: bool) {
        let t = Instant::now();
        let mut next = 60;
        let mut equal = 0;
        let mut report = 10;
        while equal < 5 {
            self.pump();
            let elapsed = t.elapsed().as_secs();
            if elapsed >= report {
                self.stats("pending");
                report += 20;
            }
            assert!(
                elapsed < if full() { 1800 } else { 90 },
                "timeout waiting for all versions"
            );
            if cuts && elapsed >= next {
                cut();
                next += 60;
            }
            if self.equal() {
                equal += 1;
            } else {
                equal = 0;
            }
        }
    }
    fn check(&self) {
        for d in &self.docs[1..] {
            compare(self.docs[0].stage(), d.stage());
        }
    }
    fn stats(&self, label: &str) {
        println!("COST {label} up={} down={} local={} wall={:.3}", net::UP.load(SeqCst),net::DOWN.load(SeqCst),net::LOCAL.load(SeqCst),self.wall.elapsed().as_secs_f64());
        println!(
            "STATS {label} hub={} pace={} elapsed_ms={} rss_kib={} hwm_kib={} max_pump_us={} receiver_max_us={} io_attempted={} max_message={} packets={} retries={} cuts={} closed={} withheld={}",
            hub(),
            net::shaped(),
            self.wall.elapsed().as_millis(),
            mem("VmRSS:"),
            mem("VmHWM:"),
            self.peak.as_micros(),
            self.join_peak.as_micros(),
            net::BYTES.load(SeqCst),
            net::MAX.load(SeqCst),
            net::PACKETS.load(SeqCst),
            net::RETRIED.load(SeqCst),
            net::CUT.load(SeqCst),
            net::CLOSED.load(SeqCst),
            net::LOST.load(SeqCst)
        );
    }
}
fn cut() {
    println!("CUT {}", net::CUT.fetch_add(1, SeqCst) + 1);
}
fn receipt(d: &mut Document, actor: usize, k: usize) {
    set(
        d,
        "/Log",
        &format!("edit_{actor}_{k}"),
        Value::String(format!("v{actor}_{k}")),
    );
}
fn verify(d: &Document, actor: usize, k: usize) {
    let p = d.stage().prim(&"/Log".parse().unwrap()).unwrap();
    assert_eq!(
        p.value(&format!("edit_{actor}_{k}")),
        Some(&Value::String(format!("v{actor}_{k}"))),
        "MISSING_EDIT {actor} {k}"
    );
}
#[test]
fn deliberate_loss() {
    let mut r = Room::new(2);
    make(&mut r.docs[0], "/Log", "Effect");
    r.start(0);
    r.start(1);
    r.settle(false);
    r.check();
    net::HOLD.store(true, SeqCst);
    receipt(&mut r.docs[0], 0, 1);
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(5) && net::LOST.load(SeqCst) == 0 {
        r.pump();
    }
    r.stats("negative");
    assert!(net::LOST.load(SeqCst) > 0);
    verify(&r.docs[0], 0, 1);
    verify(&r.docs[1], 0, 1);
}

fn frozen(d: &Stage) -> Vec<(SublayerId, Vec<PrimTree>)> {
    d.sublayers()
        .map(|l| (l.id().clone(), l.to_trees()))
        .collect()
}
#[test]
fn hour_and_return() {
    let mut r = Room::new(3);
    let d = &mut r.docs[0];
    make(d, "/Log", "Effect");
    let l = solid(d);
    let roto = effect(d, &l, "ADBE Samurai");
    let camera_layer = solid(d);
    let fx = effect(d, &camera_layer, bae_motion::camera_track::MATCH_NAME);
    r.start(0);
    r.start(1);
    r.start(2);
    r.settle(false);
    r.check();
    r.docs[2].work_offline();
    let mut auto = AutoSnapshots::new(Duration::from_secs(600));
    auto.retention = Retention::keep_all();
    let wall = SystemTime::now();
    let t = Instant::now();
    let mut versions = Vec::new();
    let mut snapshots = |d: &Document, secs: u64| {
        let delta = Duration::from_secs(secs);
        let id = auto
            .tick(
                &mut d.versions.lock().history,
                d.stage(),
                &d.author,
                wall + delta,
                t + delta,
            )
            .unwrap();
        if secs == 0 {
            assert!(id.is_none());
        } else {
            versions.push((id.expect("automatic checkpoint"), frozen(d.stage())));
        }
    };
    snapshots(&r.docs[0], 0);
    let n = if full() { 720 } else { 12 };
    let stride = if full() {
        Duration::from_secs(1)
    } else {
        Duration::from_millis(220)
    };
    let mut brush = 0;
    let mut pasted = Vec::new();
    let mut analyses = Vec::new();
    for k in 1..=n {
        for i in 0..2 {
            receipt(&mut r.docs[i], i, k);
        }
        while brush < k * if full() { 150 } else { 6 } / n {
            stroke(&mut r.docs[0], &l, brush);
            brush += 1;
            if brush % 5 == 0 {
                replay(&mut r.docs[0]);
            }
        }
        if k % (n / 6) == 1 {
            camera(&mut r.docs[1], &fx, k as u32);
            let p = r.docs[1].stage().prim(&fx).unwrap();
            let id = bae_anim::camera_points::Link::read(p.value("tracker:points"))
                .unwrap()
                .measured
                .unwrap();
            assert!(!analyses.contains(&id));
            analyses.push(id);
            replay(&mut r.docs[1]);
        }
        if k == n / 2 {
            pasted = paste(&mut r.docs[1]);
            replay(&mut r.docs[1]);
        }
        if k % (n / 6) == 0 {
            snapshots(&r.docs[0], (3600 * k / n) as u64);
        }
        let end = t + stride * k as u32;
        loop {
            r.pump();
            if Instant::now() >= end {
                break;
            }
        }
        if k % (n / 12) == 0 && (full() || k == 6) {
            cut();
            r.stats("hour");
        }
    }
    println!(
        "HOUR strokes={brush} edits_each={n} real_s={} acceleration={}",
        t.elapsed().as_secs_f64(),
        3600. / t.elapsed().as_secs_f64()
    );
    assert_eq!(versions.len(), 6);
    assert_eq!(brush, if full() { 150 } else { 6 });
    // For the two-author finish keep C closed. Neither A nor B can see its receipts.
    let mut c = r.docs.pop().unwrap();
    r.settle(false);
    r.stats("two");
    if hub(){
        assert!(net::CLOSED.load(SeqCst)<=24);
        assert!(net::LOCAL.load(SeqCst)>0);
        println!("RATIO {:.4}",net::BYTES.load(SeqCst) as f64/811648440.);
    }
    r.check();
    assert!(net::CLOSED.load(SeqCst) > 0);
    if full() {
        assert_eq!(net::CUT.load(SeqCst), 12);
        assert!(net::RETRIED.load(SeqCst) > 0);
    }
    for d in &r.docs {
        for i in 0..2 {
            for k in 1..=n {
                verify(d, i, k);
            }
        }
        assert!(
            d.stage()
                .prim(&roto)
                .unwrap()
                .attr_names()
                .iter()
                .any(|a| a.starts_with("param:"))
        );
        assert!(
            d.stage()
                .prim(&fx)
                .unwrap()
                .value("tracker:solution")
                .is_some()
        );
    }
    assert_eq!(analyses.len(), 6);
    assert_eq!(pasted.len(), if full() { 1000 } else { 10 });
    let verify_payload = |d: &Document| {
        for path in &pasted {
            assert!(d.stage().has_prim(path), "missing pasted layer {path}");
        }
        let p = d.stage().prim(&roto).unwrap();
        let Some(Value::FloatList(data)) = p.value("param:0000") else {
            panic!("missing strokes")
        };
        assert_eq!(data.len(), brush * 256 * 6);
        for (i, p) in data.chunks_exact(6).enumerate() {
            let q = xy(i);
            assert!(
                (p[4] - q[0]).abs() < 1e-8 && (p[5] - q[1]).abs() < 1e-8,
                "stroke point {i}"
            );
        }
        let p = d.stage().prim(&fx).unwrap();
        let link = bae_anim::camera_points::Link::read(p.value("tracker:points")).unwrap();
        assert_eq!(link.measured.as_ref(), analyses.last());
        assert!(
            p.value(&bae_anim::camera_points::measured_attr(
                analyses.last().unwrap()
            ))
            .is_some()
        );
    };
    for d in &r.docs {
        verify_payload(d);
    }
    let mut day = AutoSnapshots::new(Duration::from_secs(3600));
    day.retention = Retention::keep_all();
    for hour in 0..=24 {
        if hour > 0 {
            receipt(&mut c, 2, hour);
            receipt(&mut r.docs[0], 0, n + hour);
            r.pump();
        }
        let gap = Duration::from_secs(hour as u64 * 3600);
        let cp = day
            .tick(
                &mut c.versions.lock().history,
                c.stage(),
                &c.author,
                wall + gap,
                t + gap,
            )
            .unwrap();
        if hour > 0 {
            versions.push((cp.unwrap(), frozen(c.stage())));
        }
    }
    assert!(
        c.stage()
            .prim(&"/Log".parse().unwrap())
            .unwrap()
            .value("edit_0_1")
            .is_none()
    );
    c.work_online();
    r.docs.push(c);
    r.settle(false);
    r.check();
    for d in &r.docs {
        verify_payload(d);
        for k in 1..=24 {
            verify(d, 2, k);
            verify(d, 0, n + k);
        }
        for i in 0..2 {
            for k in 1..=n {
                verify(d, i, k);
            }
        }
        let guard = d.versions.lock();
        assert_eq!(
            guard.history.auto_snapshots(&Line::Main).len(),
            versions.len()
        );
        for (id, want) in &versions {
            let v = guard.history.view(d.stage(), id).unwrap();
            assert!(v.missing().is_empty());
            assert!(&frozen(v.stage()) == want, "snapshot differs {id:?}");
        }
    }
    println!(
        "CHECKED automatic={} per participant, offline clock=24h",
        versions.len()
    );
    r.stats("return");
}

fn path_key(seed: usize) -> Keyframe {
    let mut x = (seed as u64 + 1) * 33713;
    let mut noise = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        ((x as i32 as f32) / i32::MAX as f32) as f64
    };
    let mut p = BezierPath {
        closed: true,
        ..Default::default()
    };
    for i in 0..96 {
        let a = std::f64::consts::TAU * (i as f64) / 96.;
        let v = |f: f64| f as f32 as f64;
        p.vertices.push([
            v(960. + 400. * a.cos() + noise()),
            v(540. + 250. * a.sin() + noise()),
        ]);
        p.in_tangents.push([v(6. * noise()), v(6. * noise())]);
        p.out_tangents.push([v(6. * noise()), v(6. * noise())]);
    }
    Keyframe::linear(Value::Bezier(Arc::new(p)))
}
fn mask(d: &mut Document, n: usize, base: usize) -> usize {
    let l = solid(d);
    let m = run(
        d,
        "mask.create",
        json!({"layer":l,"kind":"rect","position":[500,300],"size":[200,100]}),
    );
    let path: PrimPath = m["mask"].as_str().unwrap().parse().unwrap();
    let mut size = 0;
    d.project
        .stage
        .transact(&d.author, "mask keys", |tx| {
            for i in 0..n {
                let keyframe = path_key(base + i);
                size += serde_json::to_vec(&keyframe).unwrap().len();
                SetKey.run(
                    tx,
                    SetKeyParams {
                        path: path.clone(),
                        attr: "path".into(),
                        time: Time(i as i64 * T),
                        keyframe,
                    },
                )?;
            }
            Ok::<(), CommandError>(())
        })
        .unwrap();
    d.project.stage.clear_undo();
    size
}
#[test]
fn make_floor() {
    use bae_sync::DocSet;
    let mut r = Room::new(2);
    let mib: usize = std::env::var("MIB").unwrap_or("2".into()).parse().unwrap();
    let target = mib * 1024 * 1024;
    let comps: usize = if std::env::var_os("MINI").is_some() {
        48
    } else {
        550
    };
    let d = &mut r.docs[0];
    let doc = DocKey::sublayer(&SublayerId::root());
    let mut bytes = 0usize;
    let mut keys = 0usize;
    let mut raw = 0usize;
    let mut avg = serde_json::to_vec(&path_key(0)).unwrap().len();
    for i in 0..comps {
        let vv = d.stage().version(&doc).unwrap();
        let n = (target.saturating_sub(bytes) / (comps - i))
            .div_ceil(avg)
            .max(1);
        raw += mask(d, n, keys);
        keys += n;
        bytes += d.stage().export_updates(&doc, &vv).unwrap().len();
        avg = bytes / keys;
        if i==274 {fs::write(out_path("half"),d.stage().export_snapshot(&doc).unwrap()).unwrap();}
        if i % 50 == 0 {
            println!(
                "BUILD {i} keys={keys} bytes={bytes} hwm_kib={}",
                mem("VmHWM:")
            );
        }
    }
    assert!(bytes.abs_diff(target) < target / 20);
    println!(
        "SEED comps={comps} keys={keys} update_bytes={bytes} key_bytes={raw} target_mib={mib} rss_kib={}",
        mem("VmRSS:")
    );
    let live=d.stage().document(&doc).unwrap();
    // Force a shallow baseline, independent of the product's 200 MiB cutoff.
    let bytes=live.export(bae_model::loro::ExportMode::state_only(None)).unwrap();
    println!("DATA floor={} paths={} keys={keys}",bytes.len(),d.stage().sublayer(&SublayerId::root()).unwrap().paths().count());
    fs::write(out_path("floor"),bytes).unwrap();
    fs::write(out_path("keys"),keys.to_string()).unwrap();
}
fn out_path(s:&str)->PathBuf {
    PathBuf::from(std::env::var_os("RUNNER_TEMP").unwrap()).join(s)
}
#[test]
fn swap_floor(){
    use bae_sync::{DocSet,Message,SessionConfig,SyncSession,ThreadedTransport,Transport,MemoryTransport};
    let mut stage=Stage::new();
    let id=SublayerId::root();
    let key=DocKey::sublayer(&id);
    stage.import_updates(&id,&fs::read(out_path("half")).unwrap()).unwrap();
    let start=stage.version(&key).unwrap();
    let (mut other,wire)=MemoryTransport::pair();
    let mut io=ThreadedTransport::spawn(wire,Duration::from_millis(1),||{});
    let mut cfg=SessionConfig::new(ClientId::new("reader").unwrap());
    cfg.import_budget=Some(Duration::from_millis(5));
    cfg.send_data=false;
    let mut session=SyncSession::new(cfg);
    session.pump(&mut stage,&mut io).unwrap();
    while io.backlog()>0 {std::thread::sleep(Duration::from_millis(1));}
    let rss=mem("VmRSS:");
    let data=fs::read(out_path("floor")).unwrap();
    let meta=bae_model::loro::LoroDoc::decode_import_blob_meta(&data,false).unwrap();
    assert!(!start.includes_vv(&meta.partial_end_vv));
    let end=meta.partial_end_vv;
    let t=Instant::now();
    other.send(Message::Snapshot{doc:key.clone(),version:end.clone(),data}).unwrap();
    let mut peak=Duration::ZERO;
    let mut sum=Duration::ZERO;
    let mut count=0;
    loop {
        let began=Instant::now();
        let event=session.pump(&mut stage,&mut io).unwrap();
        let took=began.elapsed();
        sum+=took;peak=peak.max(took);count+=1;
        assert!(event.errors.is_empty(),"{:?}", event.errors);
        if event.received>0 {println!("SWAP us={}",took.as_micros());}
        if stage.version(&key).unwrap()==end {break;}
        assert!(t.elapsed().as_secs()<120);
        std::thread::sleep(Duration::from_millis(3));
    }
    let peak_mem=mem("VmHWM:");
    let after=mem("VmRSS:");
    let layer=stage.sublayer(&id).unwrap();
    let keys:usize=layer.paths().flat_map(|p|layer.spec(p).unwrap().attrs.iter()).map(|(_,a)|a.keyframes.len()).sum();
    println!("FLOOR previous={} idle={rss} hwm_kib={peak_mem} end_kib={after} max_us={} total_us={} wall_us={} count={count} paths={} keys={keys}",std::env::var_os("PREVIOUS").is_some(),peak.as_micros(),sum.as_micros(),t.elapsed().as_micros(),layer.paths().count());
    assert_eq!(keys.to_string(),fs::read_to_string(out_path("keys")).unwrap());
    assert!(layer.doc().is_shallow());
}
/// Independent local edits queued behind a single link, including a forced
/// reconnect mid-segment. Each operation has a distinct raw payload.
#[test]
fn trace_wire() {
    use bae_sync::DocSet;
    let mut r = Room::new(2);
    make(&mut r.docs[0], "/Log", "Effect");
    r.start(0);
    r.start(1);
    r.settle(false);
    r.check();
    let key=bae_sync::DocKey::sublayer(&SublayerId::root());
    let mut raw=0;
    for (i,d) in r.docs.iter_mut().enumerate() {
        let before=d.stage().version(&key).unwrap();
        let mut x=112589990684267u64+i as u64;
        for k in 0..15 {
            let mut chunk=vec![0u8;1_410_000];
            for v in chunk.chunks_exact_mut(8){
                x^=x<<13; x^=x>>7; x^=x<<17;
                v.copy_from_slice(&x.to_le_bytes());
            }
            set(d,"/Log",&format!("peer{i}_{k}"),Value::Bytes(chunk.into()));
        }
        let bytes=d.stage().export_updates(&key,&before).unwrap().len();
        println!("EDIT peer={i} bytes={bytes}");
        raw+=bytes;
    }
    let at=Instant::now();
    for second in 1..=34 {
        receipt(&mut r.docs[0],0,second);
        receipt(&mut r.docs[1],1,second);
        while at.elapsed().as_secs()<second as u64 {r.pump();}
        if second==17 { cut(); }
    }
    r.settle(false);
    r.check();
    for d in &r.docs {
        for k in 1..=34 {verify(d,0,k);verify(d,1,k);}
    }
    r.stats("trace");
    println!("DISTINCT wire={raw} two_hops={} ratio={:.3}",2*raw,net::BYTES.load(SeqCst) as f64/(2*raw) as f64);
}
