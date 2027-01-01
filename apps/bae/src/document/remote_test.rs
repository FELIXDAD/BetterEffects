//! Temporary, private test bundle only. No listener; commands arrive via stdin.
use super::*;
use bae_model::{
    BezierPath, Command, Keyframe, PrimPath, Time, Value,
    commands::{SetKey, SetKeyParams},
};
use bae_sync::DocSet;
use serde_json::{Value as J, json};
use std::io::{BufRead, Write};
use std::process::ExitCode;
use std::time::Duration;
const T: i64 = 28_224_000;
fn full() -> bool {
    !cfg!(test) && std::env::var_os("BAE_TEST_MINI").is_none()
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

fn seed(d: &mut Document, mib: usize) -> J {
    if mib == 0 {
        make(d, "/Log", "Effect");
        let c = comp(d);
        for i in 0..120 {
            let layer = if i < 3 {
                run(
                    d,
                    "layer.create",
                    json!({"comp":c,"kind":"text","name":format!("Title_{i}"),"text":"Title"}),
                )
            } else {
                run(
                    d,
                    "layer.create",
                    json!({"comp":c,"kind":"solid","name":format!("Solid_{i}")}),
                )
            };
            let l = layer["path"].clone();
            let attr = match i {
                0..=2 => format!("actor{i}"),
                3 => {
                    effect(d, &l, "ADBE Samurai");
                    "roto".into()
                }
                4 => {
                    effect(d, &l, bae_motion::camera_track::MATCH_NAME);
                    "camera".into()
                }
                _ => continue,
            };
            set(d, "/Log", &attr, Value::String(l.as_str().unwrap().into()));
        }
        return json!({"layers":120});
    }
    let target = mib * 1024 * 1024;
    let comps = 550;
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
    }
    assert!(bytes.abs_diff(target) < target / 20);
    json!({"comps":comps,"keys":keys,"bytes":bytes,"raw":raw})
}
fn field(d: &Document, key: &str) -> Option<String> {
    let p = d.stage().prim(&"/Log".parse().ok()?)?;
    match p.value(key) {
        Some(Value::String(s)) => Some(s.clone()),
        _ => None,
    }
}
fn fx(d: &Document, key: &str) -> PrimPath {
    format!(
        "{}/{}/FX",
        field(d, key).unwrap(),
        bae_motion::effect::EFFECTS_FOLDER
    )
    .parse()
    .unwrap()
}

fn step(d: &mut Document, actor: usize, k: usize, n: usize) {
    let path = field(d, &format!("actor{actor}")).unwrap();
    let at = Time(k as i64 * T);
    let params = SetKeyParams {
        path: path.parse().unwrap(),
        attr: "transform:position".into(),
        time: at,
        keyframe: Keyframe::linear(Value::Vec3([k as f64, actor as f64 * 100., 0.])),
    };
    d.project
        .stage
        .transact(&d.author, "marker key", |tx| SetKey.run(tx, params))
        .unwrap();
    if k == 1 || k % 12 == 0 {
        run(
            d,
            "text.set_text",
            json!({"layer":path,"text":format!("frame {actor} {k}")}),
        );
    }
    if actor == 0 {
        let l = json!(field(d, "roto").unwrap());
        let strokes = if full() { 150 } else { 6 };
        for i in ((k - 1) * strokes / n)..(k * strokes / n) {
            stroke(d, &l, i);
            if i % 5 == 4 {
                replay(d);
            }
        }
    }
    if actor == 1 {
        if (k - 1) % (n / 6) == 0 {
            let effect = fx(d, "camera");
            camera(d, &effect, k as u32);
            replay(d);
            let p = d.stage().prim(&effect).unwrap();
            let id = bae_anim::camera_points::Link::read(p.value("tracker:points"))
                .unwrap()
                .measured
                .unwrap();
            set(
                d,
                "/Log",
                &format!("camera_{k}"),
                Value::String(bae_anim::camera_points::measured_attr(&id)),
            );
        }
        if k == n / 2 {
            let pasted = paste(d);
            replay(d);
            set(
                d,
                "/Log",
                "pasted",
                Value::String(serde_json::to_string(&pasted).unwrap()),
            );
        }
    }
    receipt(d, actor, k);
}
fn check(d: &Document, actors: usize, n: usize, steps: usize) {
    for actor in 0..actors {
        for k in 1..=steps {
            verify(d, actor, k);
        }
        if n > 0 {
            let path = field(d, &format!("actor{actor}")).unwrap().parse().unwrap();
            let root = d.stage().sublayer(&SublayerId::root()).unwrap();
            let keys = &root
                .spec(&path)
                .unwrap()
                .attrs
                .get("transform:position")
                .unwrap()
                .keyframes;
            assert_eq!(keys.len(), n);
        }
    }
    if n == 0 {
        return;
    }
    let pastes: Vec<PrimPath> = serde_json::from_str(&field(d, "pasted").unwrap()).unwrap();
    assert_eq!(pastes.len(), if full() { 1000 } else { 10 });
    assert!(pastes.iter().all(|p| d.stage().has_prim(p)));
    let roto = fx(d, "roto");
    let p = d.stage().prim(&roto).unwrap();
    let Some(Value::FloatList(data)) = p.value("param:0000") else {
        panic!("missing brush")
    };
    assert_eq!(data.len(), (if full() { 150 } else { 6 }) * 256 * 6);
    for (i, p) in data.chunks_exact(6).enumerate() {
        let q = xy(i);
        assert!((p[4] - q[0]).abs() < 1e-8 && (p[5] - q[1]).abs() < 1e-8);
    }
    let effect = fx(d, "camera");
    let p = d.stage().prim(&effect).unwrap();
    let ids = (1..=n)
        .step_by(n / 6)
        .map(|k| field(d, &format!("camera_{k}")).unwrap())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(ids.len(), 6);
    let id = bae_anim::camera_points::Link::read(p.value("tracker:points"))
        .unwrap()
        .measured
        .unwrap();
    let last = bae_anim::camera_points::measured_attr(&id);
    assert_eq!(
        last,
        field(d, &format!("camera_{}", 1 + 5 * n / 6)).unwrap()
    );
    assert!(p.value(&last).is_some());
}
fn dump(stage: &Stage, file: &str) -> anyhow::Result<usize> {
    // Per-record checksums, streamed rather than writing several GB of JSON.
    struct Digest(blake3::Hasher, fs::File);
    impl Write for Digest {
        fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
            let mut input = data;
            while let Some(i) = input.iter().position(|&x| x == b'\n') {
                self.0.update(&input[..i]);
                writeln!(self.1, "{}", self.0.finalize())?;
                self.0.reset();
                input = &input[i + 1..];
            }
            self.0.update(input);
            Ok(data.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            self.1.flush()
        }
    }
    let mut out =
        std::io::BufWriter::new(Digest(blake3::Hasher::new(), fs::File::create_new(file)?));
    let mut count = 0;
    for (index, layer) in stage.sublayers().enumerate() {
        serde_json::to_writer(
            &mut out,
            &(index, layer.id(), layer.children(&PrimPath::root())),
        )?;
        writeln!(out)?;
        let mut paths = layer.paths().collect::<Vec<_>>();
        paths.sort_unstable();
        for path in paths {
            serde_json::to_writer(
                &mut out,
                &(index, path, layer.children(path), layer.spec(path).unwrap()),
            )?;
            writeln!(out)?;
            count += 1;
        }
    }
    out.flush()?;
    Ok(count)
}

static EDIT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn resources() -> String {
    let get = |f:&str| fs::read_to_string(f).unwrap_or_default();
    let cpu = get("/proc/thread-self/schedstat");
    let io = get("/proc/thread-self/io");
    format!("{} {}",cpu.trim(),io.replace('\n', " "))
}
struct Session {
    doc: Document,
    actor: usize,
    peak: Duration,
    ticks: u64,
    errors: u64,
}
impl Session {
    fn pump(&mut self) {
        let t = Instant::now();
        let first = EDIT.swap(false, std::sync::atomic::Ordering::Relaxed);
        if first {eprintln!("TRACE before {}",resources());}
        let stats = |d: &Document| d.sharing().and_then(|s| s.connection()).map_or(0, |c| c.session().stats().bytes_sent);
        let before = stats(&self.doc);
        let sync_time = Instant::now();
        self.doc.poll_closing_links();
        if let Some(p) = self.doc.pump_sync() {
            self.errors += p.outcome.errors.len() as u64;
        }
        let dt=sync_time.elapsed();
        let sent = stats(&self.doc).saturating_sub(before);
        if sent > 0 { eprintln!("TRACE SENT bytes={} pump_us={}",sent,dt.as_micros()); }
        if first || dt.as_millis()>50 {eprintln!("TRACE pump {}us {}",dt.as_micros(),resources());}
        self.peak = self.peak.max(t.elapsed());
        self.ticks += 1;
    }
    fn command(&mut self, q: &J) -> anyhow::Result<J> {
        let d = &mut self.doc;
        let actor = self.actor;
        let num = |name: &str| q[name].as_u64().unwrap_or_default() as usize;
        let text = |name: &str| q[name].as_str().unwrap_or_default();
        let k = num("k");
        let n = num("n");
        match text("op") {
            "seed" => {
                let mib = num("mib");
                anyhow::ensure!(matches!(mib, 0 | 335 | 1331));
                let meta = seed(d, mib);
                let file = Path::new(text("file"));
                anyhow::ensure!(!file.exists());
                d.project.save_as(file)?;
                return Ok(meta);
            }
            "open" => {
                d.open(Path::new(text("file")))?;
            }
            "folder" => {
                let client = ClientId::new(&format!("artist{actor}")).unwrap();
                let t = Instant::now();
                d.share(client, Arc::new(|| {}))?;
                self.peak = t.elapsed();
                self.ticks = 0;
            }
            "share" | "join" => {
                let client = ClientId::new(&format!("artist{actor}")).unwrap();
                let t = Instant::now();
                let token = Some(text("token").to_string());
                let addr = text("address");
                let room = text("room");
                if text("op") == "share" {
                    d.share_hub(addr, room, token, client, Arc::new(|| {}));
                } else {
                    d.join_hub(addr, room, token, client, Arc::new(|| {}));
                }
                self.peak = t.elapsed();
                self.ticks = 0;
            }
            "offline" => d.work_offline(),
            "online" => d.work_online(),
            "hour" => d
                .set_retention(bae_sync::HistoryRetention::Hour)
                .map_err(|_| anyhow::anyhow!("retention"))?,
            "checkpoint" => {
                d.create_version(text("name"), "")?;
            }
            "advance" => {
                d.project.stage.set_edit_target(&SublayerId::root())?;
                make(d, "/Log", "Effect");
                eprintln!("TRACE advance");
                EDIT.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            "concurrent" => {
                d.project.stage.set_edit_target(&SublayerId::root())?;
                make(d, &format!("/N{actor}_{k}"), "Effect");
            }
            "view" => {
                let cp = d
                    .versions
                    .lock()
                    .history
                    .named_checkpoints(&Line::Main)
                    .into_iter()
                    .find(|c| c.name == text("name"))
                    .unwrap();
                let (total, replay) = bae_sync::history::view_sizes(d.stage(), Some(&cp.version));
                let free = bae_platform::memory::available_bytes();
                d.prepare_versions();
                let opened = d.view_version(&cp.id, &cp.name);
                let error = opened.err().map(|e| crate::collab::version_error(&e));
                if error.is_none() {
                    dump(d.stage(), text("file"))?;
                    d.release_closed_view(|| false);
                }
                anyhow::ensure!(d.viewing.is_none());
                return Ok(json!({"total":total,"replay":replay,"free":free,"error":error}));
            }
            "history" => {
                let guard = d.versions.lock();
                let entries = guard.history.named_checkpoints(&Line::Main);
                let mut saved = Vec::new();
                for cp in entries
                    .iter()
                    .filter(|cp| cp.name.starts_with("probe-"))
                    .take(3)
                {
                    let view = guard.history.view(d.stage(), &cp.id)?;
                    anyhow::ensure!(view.missing().is_empty());
                    let count = dump(
                        view.stage(),
                        &format!("{}-{}.jsonl", text("file"), saved.len()),
                    )?;
                    saved.push(json!([cp.name, count]));
                }
                anyhow::ensure!(saved.len() == 3);
                return Ok(json!(saved));
            }
            "step" => step(d, actor, k, n),
            "edit" => receipt(d, actor, k),
            "mark" => set(
                d,
                "/Log",
                &format!("ping_{actor}"),
                Value::String(text("value").to_string()),
            ),
            "check" => check(d, num("actors"), n, k),
            "dump" => return Ok(json!(dump(d.stage(), text("file"))?)),
            "probe" => {
                let s = d.sharing().unwrap();
                let c = s.connection().unwrap();
                return Ok(json!({
                   "confirmed":!d.unconfirmed_edits(),
                   "clean":s.clean.is_some(),
                   "queued":d.edits_to_pump(),
                   "remote":format!("{:?}",c.session().remote_versions()),
                   "notes":format!("{:?}",c.link_notes()),
                   "done":c.folder_writes_finished(),
                   "access":format!("{:?}",c.access()),
                   "history":format!("{:?}",d.versions.lock().history.version())
                }));
            }
            "status" => {
                let online = d
                    .sharing()
                    .and_then(|s| s.connection())
                    .is_some_and(|c| c.is_online());
                let ping = (0..3)
                    .map(|i| field(d, &format!("ping_{i}")))
                    .collect::<Vec<_>>();
                let nodes = d
                    .stage()
                    .sublayers()
                    .map(|l| l.paths().count())
                    .sum::<usize>();
                let confirmed = online && !d.edits_to_pump() && d.sharing().and_then(|s| s.connection()).is_some_and(|c| c.folder_writes_finished() && c.link_notes().not_written.is_empty());
                let head = bae_sync::ProjectVersion::current(d.stage()).to_json();
                let versions = d.versions.lock();
                return Ok(json!({"online":online,"confirmed":confirmed,"head":head,
                    "nodes":nodes,"ping":ping,"peak_us":self.peak.as_micros(),"ticks":self.ticks,
                    "errors":self.errors,"hour":versions.history.retention()==Some(bae_sync::HistoryRetention::Hour),
                    "versions":versions.history.named_checkpoints(&Line::Main).len()}));
            }
            "quit" => d.stop_sharing(),
            _ => anyhow::bail!("unknown operation"),
        }
        Ok(J::Null)
    }
}
fn event_loop() -> anyhow::Result<()> {
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let mut session = None;
    let mut out = std::io::stdout().lock();
    loop {
        use std::sync::mpsc::RecvTimeoutError;
        if let Some(s) = &mut session {
            Session::pump(s);
        }
        let line = match rx.recv_timeout(Duration::from_millis(12)) {
            Ok(line) => line,
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => continue,
        };
        let request: J = serde_json::from_str(&line)?;
        let t = Instant::now();
        let reply = if request["op"] == "init" {
            let actor = request["actor"].as_u64().unwrap() as usize;
            anyhow::ensure!(actor < 3 && session.is_none());
            session = Some(Session {
                doc: blank(actor),
                actor,
                peak: Duration::ZERO,
                ticks: 0,
                errors: 0,
            });
            J::Null
        } else {
            session.as_mut().unwrap().command(&request)?
        };
        writeln!(
            out,
            "{}",
            json!({"ok":true,"value":reply,"us":t.elapsed().as_micros()})
        )?;
        out.flush()?;
        if request["op"] == "quit" {
            break;
        }
    }
    Ok(())
}
pub(crate) fn serve() -> ExitCode {
    // Do not echo request payloads, local paths, addresses or credentials.
    std::panic::set_hook(Box::new(|p| {
        if let Some(loc) = p.location() {
            eprintln!("remote assertion at line {}", loc.line());
        }
    }));
    if event_loop().is_ok() {
        ExitCode::SUCCESS
    } else {
        eprintln!("remote request failed");
        ExitCode::FAILURE
    }
}

#[test]
fn remote_round_trip() {
    let tmp = tempfile::tempdir().unwrap();
    let mut s = Session {
        doc: blank(0),
        actor: 0,
        peak: Duration::ZERO,
        ticks: 0,
        errors: 0,
    };
    let file = tmp.path().join("seed.bae");
    s.command(&json!({"op":"seed","file":file})).unwrap();
    s.command(&json!({"op":"open","file":file})).unwrap();
    assert!(
        s.command(&json!({"op":"status"})).unwrap()["nodes"]
            .as_u64()
            .unwrap()
            >= 120
    );
    for k in 1..=6 {
        for actor in 0..3 {
            step(&mut s.doc, actor, k, 6);
        }
        if k % 2 == 0 {
            s.doc.create_version(&format!("probe-{k}"), "").unwrap();
        }
    }
    check(&s.doc, 3, 6, 6);
    s.command(&json!({"op":"history","file":tmp.path().join("previous")}))
        .unwrap();
    s.command(&json!({"op":"dump","file":tmp.path().join("current.jsonl")}))
        .unwrap();
}
