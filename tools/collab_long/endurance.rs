//! Temporary collaboration acceptance test; each case runs in a fresh process.
use super::*;
use bae_model::{
    Command, PrimPath, PrimTree, Time, Value,
    commands::{SetKey, SetKeyParams},
};
use bae_sync::{AutoSnapshots, ProjectVersion, Retention};
use serde_json::{Value as J, json};

use std::io::BufReader;
use std::io::{BufRead as _, Write as _};
use std::process::{Child, ChildStdout, Stdio};
struct Relay(Child, BufReader<ChildStdout>);
thread_local! { static RELAY: std::cell::RefCell<Option<Relay>> = const {std::cell::RefCell::new(None)}; }
impl Drop for Relay {
    fn drop(&mut self) {
        // The mounts stay connected until the workflow unmounts them.
        // Do not wait for them before letting cargo test return.
        drop(self.0.stdin.take());
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn start_relay(port: u16) -> String {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/collab_long/relay.py");
    let mut child = std::process::Command::new("python3")
        .arg(path)
        .arg(port.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    output.read_line(&mut line).unwrap();
    RELAY.with(|r| r.replace(Some(Relay(child, output))));
    format!("127.0.0.1:{}", line.trim().parse::<u16>().unwrap())
}
fn measure(cmd: &str) -> [u64; 11] {
    RELAY.with(|r| {
        let mut r = r.borrow_mut();
        let r = r.as_mut().unwrap();
        writeln!(r.0.stdin.as_mut().unwrap(), "{cmd}").unwrap();
        let mut line = String::new();
        r.1.read_line(&mut line).unwrap();
        line.split_whitespace()
            .map(|n| n.parse::<u64>().unwrap())
            .collect::<Vec<_>>()
            .try_into()
            .unwrap()
    })
}
use std::time::Duration;
const T: i64 = 28224000;
const TOKEN: &str = "test-token-only-0123456789";
fn fixture() -> &'static str {
    if std::env::var("CASE_NAME").as_deref() == Ok("everyday") {
        "everyday.bae"
    } else {
        "film.bae"
    }
}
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
struct Recovery {
    at: Instant,
    marks: [(ProjectVersion, bae_model::loro::VersionVector); 2],
    online: [Option<u128>; 2],
    data: [Option<u128>; 2],
    history: [Option<u128>; 2],
}
fn mark(d: &Document) -> (ProjectVersion, bae_model::loro::VersionVector) {
    (
        ProjectVersion::current(d.stage()),
        d.versions.lock().history.version(),
    )
}
struct Room {
    recoveries: Vec<Recovery>,
    last_sample: Instant,
    states: [String; 3],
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
        let file = std::path::PathBuf::from(std::env::var_os("SMB_ROOT").unwrap()).join(fixture());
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
            address = start_relay(h.local_addr().port());
            Some(h)
        } else {
            Project::new().save_as(&file).unwrap();
            start_relay(14455);
            let mounts = std::path::PathBuf::from(std::env::var_os("SMB_MOUNTS").unwrap());
            for (i, d) in docs.iter_mut().enumerate() {
                d.open(&mounts.join((i % 2).to_string()).join(fixture()))
                    .unwrap();
            }
            None
        };
        Self {
            recoveries: Vec::new(),
            last_sample: Instant::now(),
            states: std::array::from_fn(|_| String::new()),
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
            if dt.as_millis() >= 100 {
                println!("STALL actor={i} ms={}", dt.as_millis());
            }
            self.peak = self.peak.max(dt);
            if i == 0 {
                self.sender_peak = self.sender_peak.max(dt);
            }
            if i == 1 {
                self.join_peak = self.join_peak.max(dt);
            }
        }
        if self.last_sample.elapsed() >= Duration::from_millis(200) {
            self.last_sample = Instant::now();
            let need_link = self
                .recoveries
                .last()
                .is_some_and(|x| x.online.contains(&None));
            let linked = need_link && measure("stats")[9] >= 2;
            for (i, d) in self.docs.iter().enumerate() {
                let Some(c) = d.sharing().and_then(|s| s.connection()) else {
                    continue;
                };
                let state = format!(
                    "online={} attempts={} access={:?} state={:?} notes={:?}",
                    c.is_online(),
                    c.connect_attempts(),
                    c.access(),
                    c.status().state,
                    c.link_notes()
                );
                if self.states[i] != state {
                    println!(
                        "STATE t={} actor={i} {state}",
                        self.wall.elapsed().as_millis()
                    );
                    self.states[i] = state;
                }
                if i >= 2 {
                    continue;
                }
                let here = mark(d);
                let last = self.recoveries.len();
                for (idx, x) in self.recoveries.iter_mut().enumerate() {
                    let ms = x.at.elapsed().as_millis();
                    if idx + 1 == last && linked && c.is_online() && x.online[i].is_none() {
                        x.online[i] = Some(ms);
                        println!("ONLINE cut={} actor={i} ms={ms}", idx + 1);
                    }
                    if x.history[i].is_none() && x.marks.iter().all(|(_, h)| here.1.includes_vv(h))
                    {
                        x.history[i] = Some(ms);
                        println!("HISTORY_CAUGHT cut={} actor={i} ms={ms}", idx + 1);
                    }
                    if x.data[i].is_none() && x.marks.iter().all(|(p, _)| here.0.includes(p)) {
                        x.data[i] = Some(ms);
                        println!("CAUGHT cut={} actor={i} ms={ms}", idx + 1);
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_millis(12));
    }
    fn diagnose(&self) {
        use std::os::unix::fs::MetadataExt;
        if let Some(root) = std::env::var_os("SMB_ROOT") {
            let path = PathBuf::from(root).join(format!(".{}-team/updates/root", fixture()));
            for entry in std::fs::read_dir(path).unwrap().flatten() {
                if let Ok(m) = entry.metadata() {
                    println!(
                        "SERVER t={} name={:?} inode={} len={}",
                        self.wall.elapsed().as_millis(),
                        entry.file_name(),
                        m.ino(),
                        m.len()
                    );
                }
            }
        }
        for (i, d) in self.docs.iter().enumerate() {
            let (root, history) = mark(d);
            if let Some(c) = d.sharing().and_then(|s| s.connection()) {
                println!(
                    "SYNC_STATS t={} actor={i} {:?}",
                    self.wall.elapsed().as_millis(),
                    c.session().stats()
                );
                println!(
                    "ENDPOINT actor={i} t={} online={} finished={} attempts={} status={:?} notes={:?} root={root:?} history={history:?}",
                    self.wall.elapsed().as_millis(),
                    c.is_online(),
                    c.folder_writes_finished(),
                    c.connect_attempts(),
                    c.status(),
                    c.link_notes()
                );
            } else {
                println!("ENDPOINT actor={i} no connection root={root:?} history={history:?}");
            }
        }
    }
    fn missing_history(&self) {
        let all: Vec<_> = self.docs.iter().map(|d| mark(d).1).collect();
        for (i, d) in self.docs.iter().enumerate() {
            let guard = d.versions.lock();
            let doc = guard.history.doc();
            for (j, other) in all.iter().enumerate() {
                if i == j {
                    continue;
                }
                for (&peer, &end) in all[i].iter() {
                    let mut k = other.get(&peer).copied().unwrap_or(0);
                    while k < end {
                        let Some(c) = doc.get_change(bae_model::loro::ID::new(peer, k)) else {
                            println!("GAP src={i} dst={j} peer={peer} range={k}..{end} unknown");
                            break;
                        };
                        let after = (c.id.counter + c.len as i32).min(end);
                        println!(
                            "GAP src={i} dst={j} peer={peer} range={k}..{after} msg={:?}",
                            c.message
                        );
                        if after <= k {
                            break;
                        }
                        k = after;
                    }
                }
            }
        }
    }
    fn settle(&mut self, prep: bool) {
        let t = Instant::now();
        let phase = if prep { "prepare" } else { "after" };
        let mut streak = 0;
        let mut first_root = None;
        let mut combined = None;
        let mut caught = [None; 2];
        let mut report = 10;
        let mut rounds = 0;
        loop {
            self.pump();
            rounds += 1;
            let (root, history) = mark(&self.docs[0]);
            let roots = self
                .docs
                .iter()
                .all(|d| ProjectVersion::current(d.stage()) == root);
            let histories = self
                .docs
                .iter()
                .all(|d| d.versions.lock().history.version() == history);
            let done = self.docs.iter().all(|d| {
                d.sharing().and_then(|s| s.connection()).is_some_and(|c| {
                    c.is_online()
                        && c.folder_writes_finished()
                        && c.link_notes().not_written.is_empty()
                })
            });
            let elapsed = t.elapsed();
            if roots {
                first_root.get_or_insert(elapsed.as_millis());
            } else {
                first_root = None;
            }
            if !prep {
                let x = self.recoveries.last_mut().unwrap();
                for (i, d) in self.docs.iter().enumerate() {
                    let here = mark(d);
                    let ms = x.at.elapsed().as_millis();
                    if x.marks.iter().all(|(p, _)| here.0.includes(p)) {
                        x.data[i].get_or_insert(ms);
                    }
                    if x.marks.iter().all(|(_, h)| here.1.includes_vv(h)) {
                        x.history[i].get_or_insert(ms);
                    }
                    if caught[i].is_none() && x.data[i].is_some() && x.history[i].is_some() {
                        caught[i] = Some(ms);
                        println!("CAUGHT_BOTH actor={i} ms={ms}");
                    }
                }
            }
            if roots && histories {
                combined.get_or_insert(elapsed.as_millis());
            } else {
                combined = None;
            }
            if roots && histories && done {
                streak += 1;
            } else {
                streak = 0;
            }
            if elapsed.as_secs() >= report {
                self.stats("pending");
                self.diagnose();
                report += 20;
            }
            if streak >= 5 || elapsed.as_secs() >= if prep { 300 } else { 900 } {
                if !prep {
                    measure("end");
                    let left = self.docs[0].versions.lock().history.doc().get_deep_value();
                    let right = self.docs[1].versions.lock().history.doc().get_deep_value();
                    println!(
                        "TOTAL both_versions_ms={combined:?} both_received_ms={caught:?} history_values_equal={} drained={done}",
                        left == right
                    );
                    for (i, d) in self.docs.iter().enumerate() {
                        if let Some(log) = d.stage().prim(&"/Log".parse().unwrap()) {
                            let counts = [0usize, 1].map(|peer| {
                                (1..=720)
                                    .filter(|k| {
                                        log.value(&format!("edit_{peer}_{k}"))
                                            == Some(&Value::String(format!("v{peer}_{k}")))
                                    })
                                    .count()
                            });
                            println!("RECEIPTS actor={i} edits={counts:?}");
                        }
                        if let Some(p) = d
                            .stage()
                            .prim(&"/comps/Comp_1/layers/Solid_1/effects/FX".parse().unwrap())
                            && let Some(Value::FloatList(values)) = p.value("param:0000")
                        {
                            println!(
                                "CONTENT_STROKES actor={i} count={} segments={}",
                                values.len() / 1536,
                                values.len() / 6
                            );
                        }
                    }
                }
                println!(
                    "FINAL phase={phase} rounds={rounds} endpoints={} elapsed_ms={} root_ms={first_root:?} roots={roots} histories={histories} drained={done}",
                    self.docs.len(),
                    elapsed.as_millis()
                );
                self.diagnose();
                self.missing_history();
                for (idx, x) in self.recoveries.iter().enumerate() {
                    println!(
                        "RECOVERY cut={} online_ms={:?} root_ms={:?} history_ms={:?}",
                        idx + 1,
                        x.online,
                        x.data,
                        x.history
                    );
                }
                if !prep {
                    let left = self.docs[0].versions.lock().history.doc().get_deep_value();
                    let right = self.docs[1].versions.lock().history.doc().get_deep_value();
                    assert!(left == right && histories, "history entries do not match");
                }
                self.check();
                println!("CONTENT phase={phase} equal=true");
                assert!(roots, "local roots diverged");
                assert!(done, "folder writes still pending");
                if prep {
                    assert!(
                        done && histories,
                        "three writers have not finished preparing"
                    );
                }
                return;
            }
        }
    }
    fn check(&self) {
        for d in &self.docs[1..] {
            compare(self.docs[0].stage(), d.stage());
        }
    }
    fn stats(&self, label: &str) {
        let [
            up,
            down,
            sent,
            got,
            extra,
            packets,
            retries,
            cuts,
            closed,
            links,
            ms,
        ] = measure("stats");
        println!(
            "COST {label} up={up} down={down} forwarded_up={sent} forwarded_down={got} retransmission_bytes={extra} elapsed_ms={ms} packets={packets} retries={retries} cuts={cuts} closed={closed} links={links}"
        );
        println!(
            "STATS {label} elapsed_ms={} rss_kib={} hwm_kib={} max_pump_us={} sender_max_us={} receiver_max_us={}",
            self.wall.elapsed().as_millis(),
            mem("VmRSS:"),
            mem("VmHWM:"),
            self.peak.as_micros(),
            self.sender_peak.as_micros(),
            self.join_peak.as_micros()
        );
    }
}
fn cut() {
    println!("CUT {:?}", measure("cut"));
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
    r.settle(true);
    r.docs[2].work_offline();
    measure("begin");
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
            let marks = [mark(&r.docs[0]), mark(&r.docs[1])];
            cut();
            r.recoveries.push(Recovery {
                at: Instant::now(),
                marks,
                online: [None; 2],
                data: [None; 2],
                history: [None; 2],
            });
            r.stats("hour");
            r.diagnose();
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
    let _c = r.docs.pop().unwrap();
    let catchup = Instant::now();
    r.settle(false);
    r.stats("two");
    let [_, _, _, _, _, _, retries, cuts, closed, _, _] = measure("stats");
    println!(
        "FOLDER catchup_ms={} peak_us={}",
        catchup.elapsed().as_millis(),
        r.peak.as_micros()
    );
    assert_eq!(cuts, 12);
    assert_eq!(closed, 24);
    assert!(retries > 0);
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
            let start = xy(if i % 256 == 0 { i } else { i - 1 });
            assert!(
                p[0] == 0.
                    && p[1] == 10.
                    && (p[2] - start[0]).abs() < 1e-8
                    && (p[3] - start[1]).abs() < 1e-8
            );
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
    println!("CHECKED two complete projects and all receipts");
}
