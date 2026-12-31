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
fn live(doc: &Document, comp: &PrimPath, layer: &PrimPath) {
    use bae_ui::{Workbench, WorkbenchContext};
    use bae_ui_motion::SharedSession;
    bae_platform::record_launches();
    let mut modules = bae_app::AppBuilder::new();
    modules
        .add_module(bae_effects::EffectsModule)
        .add_module(bae_ui::UiModule)
        .add_module(bae_ui_motion::MotionUiModule);
    let mut app = modules.build();
    app.insert_resource(bae_gpu::testing::shared_context().unwrap());
    app.insert_resource(Arc::new(bae_gpu::viewport::ViewportTextureRegistry::new()));
    let menus = app.registry::<bae_ui::MenuItemSpec>();
    let mut wb = Workbench::new(&mut app, Default::default());
    let ctx = bae_ui::testing::ctx_with_fonts();
    let session = app.resource::<SharedSession>().unwrap().clone();
    {
        let mut s = session.lock();
        s.open_comp(comp);
        s.selected_items = vec![comp.clone()];
        s.selected_layers = vec![layer.clone()];
    }
    let prefs = bae_prefs::Preferences::default();
    let mut auto = crate::autosave::AutoSave::default().on_worker(Arc::new(|| {}));
    let due = auto.deadline(&prefs).unwrap();
    let mut generation = 0_u64;
    let mut draw = |saving: bool| {
        let t = Instant::now();
        let result = if saving {
            auto.tick(due, &prefs, doc, None)
        } else {
            None
        };
        let b = Instant::now();
        let stage = doc.stage();
        std::hint::black_box(doc.state());
        std::hint::black_box(doc.undo_state());
        let cx = WorkbenchContext {
            stage,
            author: &doc.author,
            resources: app.resources(),
            title: "Local",
            dirty: doc.is_dirty(),
        };
        let c = Instant::now();
        session.keep_sound();
        {
            let mut s = session.lock();
            s.sync_playback(stage);
            s.tick(Instant::now());
        }
        let d = Instant::now();
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1920., 1080.),
            )),
            ..Default::default()
        };
        let out = ctx.run_ui(raw, |ui| {
            let _ = wb.ui(ui, &cx, |_| {});
        });
        let e = Instant::now();
        generation += 1;
        let menu = bae_ui::menu::MenuContext::new(stage, app.resources(), wb.active_workspace())
            .with_focused(wb.focused_panel().map(|p| p.as_str()))
            .with_generation(generation);
        for item in menus.snapshot().iter() {
            let spec = item.item();
            std::hint::black_box((
                spec.is_enabled(&menu),
                spec.is_checked(&menu),
                spec.label(&menu),
            ));
        }
        let f = Instant::now();
        let meshes = ctx.tessellate(out.shapes, out.pixels_per_point);
        std::hint::black_box(meshes.len());
        drop(meshes);
        drop(out.textures_delta);
        let end = Instant::now();
        (
            [b - t, c - b, d - c, e - d, f - e, end - f, end - t].map(|v| v.as_micros()),
            result,
        )
    };
    for _ in 0..15 {
        let _ = draw(false);
        std::thread::sleep(Duration::from_millis(16));
    }
    for saving in [false, true] {
        let mut data = Vec::new();
        let mut last = Instant::now();
        let begin = last;
        let mut gap = Duration::ZERO;
        loop {
            let start = Instant::now();
            let (times, result) = draw(saving);
            gap = gap.max(start - last);
            last = start;
            data.push(times);
            if let Some(result) = result {
                let target = result.unwrap();
                println!("AUTO file_bytes={}", target.metadata().unwrap().len());
                break;
            }
            if !saving && data.len() == 180 {
                break;
            }
            assert!(begin.elapsed().as_secs() < 240);
            std::thread::sleep(Duration::from_micros(16667).saturating_sub(start.elapsed()));
        }
        let n = data.len();
        let first = data[0];
        let last = data[n - 1];
        data.sort_unstable_by_key(|row| row[6]);
        let max: Vec<_> = (0..7)
            .map(|i| data.iter().map(|r| r[i]).max().unwrap())
            .collect();
        println!(
            "UI saving={saving} n={n} ms={:.3} max_gap_us={} over16={} median_us={} p99_us={} slowest={:?} maximum={max:?} first={first:?} last={last:?}",
            begin.elapsed().as_secs_f64() * 1000.,
            gap.as_micros(),
            data.iter().filter(|x| x[6] > 16000).count(),
            data[n / 2][6],
            data[99 * n / 100][6],
            data[n - 1]
        );
    }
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
    } else {
        modify(&mut d, &layer, 81.);
        live(&d, &comps[0], &layer);
        idle("idle_ui");
    }
    mark("end", start);
    std::hint::black_box(&d);
}
pub fn probe() {
    let path = PathBuf::from(std::env::var_os("FIXTURE").unwrap());
    let ae = path.extension().unwrap() == "aep";
    match std::env::var("CASE").unwrap().as_str() {
        "generate" => seed(&path, ae),
        "measure" => measure(&path, ae),
        _ => panic!(),
    }
}
