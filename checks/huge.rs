use super::*;
use bae_model::{
    BezierPath, Command, Keyframe, PrimPath, PrimTree, Time, Value,
    commands::{SetKey, SetKeyParams},
};
use bae_sync::DocSet;
use serde_json::{Value as J, json};
use std::time::Duration;
const T: i64 = 28224000;
fn full() -> bool {
    std::env::var_os("LONG").is_some()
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
fn mark(name: &str, t: Instant) {
    let elapsed = t.elapsed().as_secs_f64() * 1000.;
    let available = fs::read_to_string("/proc/meminfo")
        .unwrap()
        .lines()
        .find(|r| r.starts_with("MemAvailable:"))
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .to_owned();
    println!(
        "PROBE {name} ms={elapsed:.3} rss={} hwm={} avail={available}",
        mem("VmRSS:"),
        mem("VmHWM:")
    );
}
fn idle(name: &str) {
    let t = Instant::now();
    std::thread::sleep(Duration::from_secs(2));
    mark(name, t);
}
fn seed(path: &Path, ae: bool) {
    let mut doc0 = blank(0);
    let d = &mut doc0;
    let t = Instant::now();
    if ae {
        let n = std::env::var("KEYS")
            .unwrap_or("192".into())
            .parse()
            .unwrap();
        let comps = if full() { 550 } else { 5 };
        for i in 0..comps {
            mask(d, n, i * n);
            if i % 50 == 0 {
                mark("building-ae", t);
            }
        }
        let model = bae_interop_ae::export::export(d.stage(), &Default::default());
        let bytes = bae_interop_ae::aep::encode(&model, &|_: &str| None).unwrap();
        fs::write(path, &bytes).unwrap();
        println!(
            "GENERATED ae comps={comps} keys={} file_bytes={}",
            n * comps,
            bytes.len()
        );
    } else {
        let mib: usize = std::env::var("MIB").unwrap_or("2".into()).parse().unwrap();
        let target = mib * 1024 * 1024;
        let comps: usize = if full() { 550 } else { 5 };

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

        d.save_as(path).unwrap();
        println!(
            "GENERATED native file_bytes={}",
            path.metadata().unwrap().len()
        );
    }
    mark("seed", t);
}
fn modify(doc: &mut Document, layer: &PrimPath, value: f64) {
    let t = Instant::now();
    let inv = Invocation::with_params(
        "attr.set",
        json!({"path":layer,"attr":"transform:opacity","value":Value::Float(value)}),
    );
    assert!(matches!(doc.run(&inv), Outcome::Changed));
    assert!(doc.is_dirty());
    mark("edit", t);
}
fn manual(doc: &mut Document, name: &str, dest: Option<&Path>) {
    let t = Instant::now();
    match dest {
        Some(p) => doc.save_as(p).unwrap(),
        None => doc.save().unwrap(),
    }
    let begin = t.elapsed();
    let mut poll = Duration::ZERO;
    loop {
        let at = Instant::now();
        let answer = doc.poll_save();
        poll = poll.max(at.elapsed());
        if let Some(done) = answer {
            done.result.unwrap();
            let elapsed = t.elapsed();
            println!(
                "SAVE {name} begin_us={} max_poll_us={} elapsed_ms={:.3} file_bytes={}",
                begin.as_micros(),
                poll.as_micros(),
                elapsed.as_secs_f64() * 1000.,
                done.target.metadata().unwrap().len()
            );
            break;
        }
        assert!(t.elapsed().as_secs() < 360 && doc.is_saving());
        std::thread::sleep(Duration::from_millis(2));
    }
    mark(name, t);
}
fn auto_probe(doc: &Document) {
    let prefs = bae_prefs::Preferences::default();
    let mut auto = crate::autosave::AutoSave::default().on_worker(Arc::new(|| {}));
    let due = auto.deadline(&prefs).unwrap();
    let t = Instant::now();
    let mut last = t;
    let mut high = [Duration::ZERO; 6];
    let mut count = 0;
    let mut first = 0;
    let mut spikes = 0;
    loop {
        let start = Instant::now();
        high[0] = high[0].max(start - last);
        last = start;
        let result = auto.tick(due, &prefs, doc, None);
        let b = Instant::now();
        if count == 0 {
            first = (b - start).as_micros();
        }
        std::hint::black_box(doc.is_dirty());
        let c = Instant::now();
        std::hint::black_box(doc.undo_state());
        let e = Instant::now();
        std::hint::black_box(doc.state());
        let end = Instant::now();
        for (i, d) in [b - start, c - b, e - c, end - e, end - start]
            .into_iter()
            .enumerate()
        {
            high[i + 1] = high[i + 1].max(d);
        }
        if end - start > Duration::from_millis(16) {
            spikes += 1;
        }
        count += 1;
        if let Some(out) = result {
            let copy = out.unwrap();
            println!(
                "AUTO begin_us={first} polls={count} over16={spikes} max_us_gap_tick_dirty_undo_state_all={:?} file_bytes={}",
                high.map(|d| d.as_micros()),
                copy.metadata().unwrap().len()
            );
            break;
        }
        assert!(t.elapsed().as_secs() < 360, "auto not completed");
        std::thread::sleep(Duration::from_millis(2));
    }
    mark("autosave", t);
}
fn measure(path: &Path, ae: bool) {
    use bae_render::{AnimEvaluator, CompEvaluator, RenderPurpose, RenderRequest, Renderer};
    let mut d = blank(9);
    d.save_on_worker(Arc::new(|| {}));
    let gpu = bae_gpu::testing::shared_context().expect("software Vulkan");
    let mut renderer = Renderer::new(gpu.clone());
    let mut eval = AnimEvaluator::new(None).with_purpose(RenderPurpose::Preview);
    let start = Instant::now();
    mark("base", start);
    println!("INPUT bytes={}", path.metadata().unwrap().len());
    let t = Instant::now();
    let (opened, from_ae) = crate::files::read_project(path, &|_| None).unwrap();
    mark("load", t);
    let s = Instant::now();
    match from_ae {
        Some((source, _)) => d.replace_from_ae(opened, source),
        None => d.replace(opened),
    }
    mark("replace", s);
    mark("open", t);
    let s = Instant::now();
    let comps = d
        .stage()
        .traverse()
        .into_iter()
        .filter(|p| {
            d.stage()
                .prim(p)
                .is_some_and(|v| v.is_a(&bae_model::PrimType::COMP))
        })
        .collect::<Vec<_>>();
    println!("COMPS {}", comps.len());
    assert_eq!(comps.len(), if full() { 550 } else { 5 });
    let c = eval.evaluate(d.stage(), &comps[0], Time::ZERO).unwrap();
    let layer = c.layers[0].path.clone();
    mark("select_eval", s);
    let s = Instant::now();
    let frame = renderer
        .render_frame(
            &c,
            &RenderRequest {
                purpose: RenderPurpose::Preview,
                ..Default::default()
            },
        )
        .unwrap();
    assert!(!frame.incomplete && frame.effect_failures.is_empty());
    let pix = bae_gpu::transfer::read_texture(&gpu, &frame.image.texture).unwrap();
    mark("render_read", s);
    mark("first", t);
    println!(
        "PIXELS {}x{} masks={}",
        pix.width,
        pix.height,
        c.layers[0].masks.len()
    );
    drop(pix);
    drop(frame);
    drop(c);
    idle("idle_open");
    if ae {
        for _ in 0..60 {
            std::thread::sleep(Duration::from_millis(500));
            if bae_model::PROBE_DONE.load(std::sync::atomic::Ordering::Acquire) {
                break;
            }
        }
        assert!(bae_model::PROBE_DONE.load(std::sync::atomic::Ordering::Acquire));
        idle("idle_encoded");

        fn inspect(where_:&str){
            let i=unsafe{libc::mallinfo2()};
            println!("HEAP {where_} live={} mmap={} free={} rss_kib={}", i.uordblks, i.hblkhd,i.fordblks,mem("VmRSS:"));
        }
        inspect("before");
        unsafe{libc::malloc_trim(0);}
        inspect("trimmed");
        drop(eval);
        drop(renderer);
        drop(d);
        unsafe{libc::malloc_trim(0);}
        inspect("dropped");
        return;
    } else {
        let copy = path.with_file_name("whole.bae");
        manual(&mut d, "whole", Some(&copy));
        modify(&mut d, &layer, 81.);
        manual(&mut d, "small", None);
        modify(&mut d, &layer, 79.);
        auto_probe(&d);
        let u = Instant::now();
        assert!(matches!(
            d.run(&Invocation::new(ids::UNDO)),
            Outcome::Changed
        ));
        mark("undo", u);
        assert!(d.undo_state().1.is_some());
        idle("idle_after");
    }
    mark("end", start);
    std::hint::black_box(&d);
}
pub fn probe() {
    let path = PathBuf::from(std::env::var_os("FIXTURE").unwrap());
    let ae = path.extension().unwrap() == "aep";
    match std::env::var("CASE").unwrap().as_str() {
        "generate" => seed(&path, ae),
        "legacy" => {
            let old=bae_model::Project::open(&path).unwrap();
            let count=old.stage.traverse().into_iter().filter(|p|old.stage.prim(p).is_some_and(|v|v.is_a(&bae_model::PrimType::COMP))).count();
            println!("OLD READER {count}");
            assert_eq!(count,550);
        }
        "measure" => measure(&path, ae),
        _ => panic!(),
    }
}
