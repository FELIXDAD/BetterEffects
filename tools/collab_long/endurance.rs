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
                elapsed < if full() { 1200 } else { 90 },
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
fn first_join() {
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
    assert!(
        r.docs[1]
            .stage()
            .sublayers()
            .all(|l| l.paths().next().is_none())
    );
    r.start(0);
    r.wall = Instant::now();
    r.start(1);
    let mut next_cut = 60;
    let mut report = 10;
    let mut first = None;
    let mut requested = false;
    let mut quiet = None;
    let mut observed = 0;
    let mut next_check = Duration::ZERO;
    let mut detail = 0;
    let mut probe_peak = Duration::ZERO;
    let mut ack_peak = Duration::ZERO;
    loop {
        r.pump();
        let elapsed = r.wall.elapsed();
        if elapsed.as_secs() >= report {
            r.stats("pending");
            println!(
                "PROGRESS replaced={} skipped={} requested={requested} first_ms={first:?}",
                net::REPLACED.load(SeqCst),
                net::SKIPPED.load(SeqCst)
            );
            report += 30;
        }
        // Five simulated minutes per minute of wall time for one hour.
        // Leave the connection up afterwards, counting the drain separately.
        if full() && net::shaped() && elapsed.as_secs() >= next_cut && next_cut <= 720 {
            cut();
            quiet = None;
            requested = false;
            next_cut += 60;
            continue;
        }
        if elapsed.as_secs() >= if full() { 2100 } else { 150 } {
            r.stats("timeout");
            panic!(
                "INCOMPLETE first_ms={first:?} replaced={} skipped={} requested={requested}",
                net::REPLACED.load(SeqCst),
                net::SKIPPED.load(SeqCst)
            );
        }
        if elapsed < next_check {
            continue;
        }
        next_check = elapsed + Duration::from_millis(125);
        let probe = Instant::now();
        let equal = r.equal();
        probe_peak = probe_peak.max(probe.elapsed());
        if !equal {
            quiet = None;
            continue;
        }
        if first.is_none() {
            first = Some(r.wall.elapsed().as_millis());
            r.stats("content_equal");
        }
        let count = net::REPLACED.load(SeqCst);
        let skipped = net::SKIPPED.load(SeqCst);
        if !hub() && count == 0 && !skipped {
            continue;
        }
        if observed != count {
            observed = count;
            requested = false;
            quiet = None;
        }
        if !requested {
            if !r.docs.iter().all(|d| {
                d.sharing
                    .as_ref()
                    .is_some_and(|s| s.online && s.others_here)
            }) {
                continue;
            }
            // Expire the timer and use the normal nonblocking receipt path.
            // A busy document retries on subsequent pumps.
            for (i, d) in r.docs.iter_mut().enumerate() {
                let t = Instant::now();
                d.sharing.as_mut().unwrap().receipt = None;
                d.record_readers(true, false);
                let dt = t.elapsed();
                println!("RECEIPT artist{i} us={}", dt.as_micros());
                ack_peak = ack_peak.max(dt);
                let peak = if i == 0 {
                    &mut r.sender_peak
                } else {
                    &mut r.join_peak
                };
                *peak = (*peak).max(dt);
            }
            requested = true;
            continue;
        }
        let probe = Instant::now();
        let head = ProjectVersion::current(r.docs[0].stage());
        let mut durable = true;
        let mut complete = true;
        for (i, d) in r.docs.iter().enumerate() {
            let readers = d.versions.lock().history.readers();
            let acks = ["artist0", "artist1"].map(|client| {
                readers
                    .iter()
                    .any(|(id, _, at)| id == client && *at == head)
            });
            let clean = d.nothing_unconfirmed();
            let c = d.sharing().unwrap().connection().unwrap();
            let idle = hub() || c.folder_writes_finished();
            if elapsed.as_secs() >= detail {
                println!(
                    "ACK artist{i} readers={} acks={acks:?} clean={clean} idle={idle} online={} unsaved={}",
                    readers.len(),
                    c.is_online(),
                    c.link_notes().not_written.len()
                );
            }
            complete &= acks == [true, true];
            // The folder does not refresh Hello periodically. A stale
            // clean point alone does not mean work is outstanding. Check the
            // actual worker queue, unsynced flag, writer notes and receipts.
            durable &= if hub() {
                clean && !c.status().unsynced
            } else {
                idle && !d.edits_to_pump() && c.link_notes().not_written.is_empty()
            };
        }
        if elapsed.as_secs() >= detail {
            detail = elapsed.as_secs() + 5;
        }
        probe_peak = probe_peak.max(probe.elapsed());
        if !complete {
            quiet = None;
            continue;
        }
        // Presence can briefly enqueue a packet even after the writes are
        // durable. Require a drained sample at the end of the stable interval.
        if quiet.get_or_insert_with(Instant::now).elapsed() >= Duration::from_secs(3) && durable {
            break;
        }
    }
    r.stats("joined");
    let late = r.sender_peak.max(r.join_peak) > Duration::from_millis(100);
    let coverage = if hub() {
        "hub"
    } else if observed > 0 {
        "replaced"
    } else {
        "NOT_COVERED"
    };
    println!(
        "GATE first_ms={} settled_ms={} sender_us={} receiver_us={} receipt_us={} probe_us={} replaced={observed} coverage={coverage} receipts=both drain_ms={} late={late}",
        first.unwrap(),
        r.wall.elapsed().as_millis(),
        r.sender_peak.as_micros(),
        r.join_peak.as_micros(),
        ack_peak.as_micros(),
        probe_peak.as_micros(),
        if net::shaped() {
            r.wall.elapsed().as_millis().saturating_sub(720000)
        } else {
            0
        }
    );
    r.check();
    if full() && net::shaped() {
        assert!(net::CLOSED.load(SeqCst) > 0 && net::RETRIED.load(SeqCst) > 0);
    }
    assert!(!late, "UI_LIMIT_EXCEEDED");
    // A project over the record limit can exercise updates only. Require a
    // separate actual compaction case in the suite, even on a large runner.
    assert!(
        hub() || observed > 0 || (mib == 1331 && net::SKIPPED.load(SeqCst)),
        "COMPACTION_NOT_COVERED"
    );
}
#[derive(Default)]
struct Savings {
    before: usize,
    after: usize,
    coords: usize,
    changed: usize,
}
impl Savings {
    fn shorten(&mut self, trees: &mut [PrimTree]) {
        for tree in trees {
            for attr in tree.spec.attrs.values_mut() {
                for v in attr
                    .value
                    .iter_mut()
                    .chain(attr.keyframes.values_mut().map(|k| &mut k.value))
                {
                    if let Value::Bezier(p) = v {
                        let p = Arc::make_mut(p);
                        self.before += serde_json::to_vec(&p).unwrap().len();
                        for x in p
                            .vertices
                            .iter_mut()
                            .chain(&mut p.in_tangents)
                            .chain(&mut p.out_tangents)
                            .flatten()
                        {
                            let f = *x as f32;
                            let short = serde_json::to_string(&f).unwrap();
                            let y: f64 = serde_json::from_str(&short).unwrap();
                            assert_eq!(f.to_bits(), (y as f32).to_bits());
                            self.coords += 1;
                            self.changed += usize::from(x.to_bits() != y.to_bits());
                            *x = y;
                        }
                        self.after += serde_json::to_vec(&p).unwrap().len();
                    }
                }
            }
            self.shorten(&mut tree.children);
        }
    }
}
fn persisted(label: &str, doc: &bae_interop_ae::Interchange) -> Vec<u8> {
    use bae_sync::DocSet;
    let mut project = Project::new();
    bae_interop_ae::open_document_into(doc, Path::new("mask.aep"), &mut project.stage, &|_| None)
        .unwrap();
    let root = DocKey::sublayer(&SublayerId::root());
    let bytes = project
        .stage
        .export_updates(&root, &VersionVector::default())
        .unwrap()
        .len();
    let tmp = tempfile::tempdir().unwrap();
    let saved = tmp.path().join("mask.bae");
    project.save_as(&saved).unwrap();
    let back = Project::open(&saved).unwrap();
    let ae = bae_interop_ae::export::export(&back.stage, &Default::default());
    let encoded = bae_interop_ae::aep::encode(&ae, &|_: &str| None).unwrap();
    println!(
        "PACK {label} update_bytes={bytes} file_bytes={} roundtrip_bytes={}",
        saved.metadata().unwrap().len(),
        encoded.len()
    );
    encoded
}
#[test]
fn coordinates() {
    let mut d = blank(0);
    for i in 0..4 {
        mask(&mut d, 64, i * 64);
    }
    let encode =
        |p: &bae_interop_ae::Interchange| bae_interop_ae::aep::encode(p, &|_: &str| None).unwrap();
    let input = encode(&bae_interop_ae::export::export(
        d.stage(),
        &Default::default(),
    ));
    let mut read = bae_interop_ae::read_project_bytes(Path::new("mask.aep"), &input).unwrap();
    let before = persisted("double", &read);
    let a = encode(&read);
    assert!(a == encode(&read), "baseline varies");
    let mut s = Savings::default();
    s.shorten(&mut read.prims);
    assert!(s.coords >= 256 * 96 * 6);
    let b = encode(&read);
    let after = persisted("short", &read);
    println!(
        "PACK roundtrip_diff={} first_diff={:?}",
        before.iter().zip(&after).filter(|(l, r)| l != r).count()
            + before.len().abs_diff(after.len()),
        before.iter().zip(&after).position(|(l, r)| l != r)
    );
    let mismatch = a.iter().zip(&b).filter(|(l, r)| l != r).count() + a.len().abs_diff(b.len());
    println!(
        "SHORT coords={} f64_changed={} before={} after={} input={} baseline={} shortened={} bytes_changed={} first_diff={:?}",
        s.coords,
        s.changed,
        s.before,
        s.after,
        input.len(),
        a.len(),
        b.len(),
        mismatch,
        a.iter().zip(&b).position(|(l, r)| l != r)
    );
}

#[test]
fn legacy() {
    let mut r = Room::new(1);
    make(&mut r.docs[0], "/New", "Effect");
    r.start(0);
    let mode = if hub() { "hub" } else { "folder" };
    let endpoint = if hub() {
        r.addr.clone()
    } else {
        r.file.display().to_string()
    };
    let mut peers: Vec<(Child, PathBuf)> = Vec::new();
    for n in ["14", "15"] {
        let output = r._tmp.path().join(format!("{n}.json"));
        let p = Process::new(format!("./old{n}"))
            .args([n, mode, &endpoint, &format!("seeds/{n}.bae")])
            .arg(&output)
            .spawn()
            .unwrap();
        peers.push((p, output));
    }
    let t = Instant::now();
    while !["/From14", "/From15", "/Seen14", "/Seen15"]
        .iter()
        .all(|p| r.docs[0].stage().has_prim(&p.parse().unwrap()))
    {
        r.pump();
        assert!(t.elapsed().as_secs() < 90, "legacy handshake");
        for (p, _) in &mut peers {
            assert!(p.try_wait().unwrap().is_none());
        }
    }
    make(&mut r.docs[0], "/Commit", "Effect");
    let expected = serde_json::to_value(
        r.docs[0]
            .stage()
            .sublayer(&SublayerId::root())
            .unwrap()
            .to_trees(),
    )
    .unwrap();
    for (mut child, out) in peers {
        while child.try_wait().unwrap().is_none() {
            r.pump();
            assert!(t.elapsed().as_secs() < 95);
        }
        assert!(child.wait().unwrap().success());
        assert_eq!(
            expected,
            serde_json::from_slice::<J>(&fs::read(out).unwrap()).unwrap()
        );
    }
    let path = PathBuf::from(format!("evidence/{mode}.bae"));
    r.docs[0].save_copy(&path).unwrap();
    let saved = Project::open(path).unwrap();
    compare(r.docs[0].stage(), &saved.stage);
    fs::write(
        format!("evidence/{mode}.json"),
        serde_json::to_vec(&bae_model::export_flattened_json(&saved.stage)).unwrap(),
    )
    .unwrap();
    r.stats("legacy");
}

#[test]
fn unique_bytes() {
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
    use bae_sync::DocSet;
    for d in &mut r.docs {d.work_offline();}
    let initial:Vec<_>=r.docs.iter().map(|d| {
       (d.stage().doc_keys().into_iter().map(|k| (k.clone(),d.stage().version(&k).unwrap())).collect::<Vec<_>>(),
        d.versions.lock().history.version())
    }).collect();
    let totals=|d:&Document, i:usize| {
        let project:usize=initial[i].0.iter().map(|(k,vv)| d.stage().export_updates(k,vv).unwrap().len()).sum();
        let history=d.versions.lock().history.export_updates(&initial[i].1).unwrap().len();
        let key=bae_sync::DocKey::sublayer(&SublayerId::root());
        let snapshot=d.stage().export_snapshot(&key).unwrap();
        println!("UNIQUE peer={i} bytes={project} history={history} snapshot={}",snapshot.len());
        (project+history,snapshot)
    };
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
    }
    assert_eq!((brush,analyses.len(),pasted.len()),(150,6,1000));
    let (a,own)=totals(&r.docs[0],0);
    let (b,foreign)=totals(&r.docs[1],1);
    println!("DISTINCT total={} two_hops={} hub_attempts={} ratio={:.3}",a+b,2*(a+b),1807323388u64,1807323388./(2*(a+b)) as f64);
    // Reproduce a file reader receiving a large snapshot while its local
    // history includes hundreds of edits. Time both directions.
    let key=bae_sync::DocKey::sublayer(&SublayerId::root());
    for (i,snapshot) in [(0,foreign),(1,own)] {
        let before=Instant::now();
        r.docs[i].project.stage.import_updates_batch(&SublayerId::root(),&[snapshot]).unwrap();
        println!("MERGE i={i} us={}",before.elapsed().as_micros());
    }
    compare(r.docs[0].stage(),r.docs[1].stage());
    let mut previous=r.docs[1].stage().version(&key).unwrap();
    for k in 0..5{
        receipt(&mut r.docs[1],1,n+k+1);
        let chunk=r.docs[1].stage().export_updates(&key,&previous).unwrap();
        previous=r.docs[1].stage().version(&key).unwrap();
        let bytes=chunk.len();
        let before=Instant::now();
        r.docs[0].project.stage.import_updates_batch(&SublayerId::root(),&[chunk]).unwrap();
        println!("SMALL k={k} bytes={bytes} us={}",before.elapsed().as_micros());
    }
    compare(r.docs[0].stage(),r.docs[1].stage());
}
