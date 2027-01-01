//! Generate one synthetic AE file per process, then measure it in a fresh
//! process. Set BAE_MEMORY_PROJECT to the file, named after a case below.
//! For movies, put a ten-minute 320x180 QuickTime Animation sample.mov beside it.

use super::*;
use bae_interop_ae::{Interchange, aep, format::Generator, names};
use bae_model::{
    AttrSpec, BezierPath, FrameRate, Keyframe, PrimSpec, PrimTree, PrimType, Time, Value,
};
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn path() -> PathBuf {
    std::env::var_os("BAE_MEMORY_PROJECT")
        .expect("BAE_MEMORY_PROJECT")
        .into()
}

fn node(name: &str, ty: PrimType, attrs: &[(&str, Value)]) -> PrimTree {
    let mut spec = PrimSpec::def(ty);
    for &(k, ref v) in attrs {
        spec.attrs.insert(k.into(), AttrSpec::with_value(v.clone()));
    }
    PrimTree {
        name: name.into(),
        spec,
        children: vec![],
    }
}

fn group(name: &str, children: Vec<PrimTree>) -> PrimTree {
    PrimTree {
        name: name.into(),
        spec: PrimSpec::default(),
        children,
    }
}

fn paint() -> PrimTree {
    let mut paint = node(
        "Paint",
        PrimType::EFFECT,
        &[
            ("match_name", Value::String("ADBE Paint".into())),
            ("name", Value::String("Paint".into())),
        ],
    );
    for i in 0..512 {
        let points = BezierPath {
            vertices: (0..256)
                .map(|j| [j as f64, ((i + j / 8) % 180) as f64])
                .collect(),
            in_tangents: vec![[0.; 2]; 256],
            out_tangents: vec![[0.; 2]; 256],
            ..Default::default()
        };
        paint.children.push(node(
            &format!("s{i}"),
            PrimType::PAINT_STROKE,
            &[
                ("out_point", Value::Time(Time::from_seconds(60.))),
                (
                    &names::encode_names(&["ADBE Paint Shape"]),
                    Value::Bezier(Arc::new(points)),
                ),
            ],
        ));
    }
    group("effects", vec![paint])
}

#[test]
#[ignore = "generate BAE_MEMORY_PROJECT"]
fn generate_case() {
    let path = path();
    let case = path.file_stem().unwrap().to_str().unwrap();
    let mut doc = Interchange::new(Generator {
        name: "memory".into(),
        version: "1".into(),
    });
    let rate = FrameRate::FPS_25;
    let length = Value::Time(Time::from_seconds(600.));
    let mut comp = node(
        "Main",
        PrimType::COMP,
        &[
            ("name", Value::String("Main".into())),
            ("width", Value::Int(640)),
            ("height", Value::Int(360)),
            ("frame_rate", Value::FrameRate(rate)),
            ("duration", length.clone()),
        ],
    );
    let (count, w, h) = match case {
        "keys" => (10, 320, 180),
        "layers" => (1200, 320, 180),
        "movies" => (73, 320, 180),
        "large" => (4, 8192, 8192),
        "paint" | "small" | "opaque" | "state" => (1, 320, 180),
        _ => panic!("unknown case"),
    };
    let mut assets = Vec::new();
    let mut layers = Vec::new();
    for i in 0..count {
        let kind = Value::Enum(if case == "movies" { "footage" } else { "solid" }.into());
        let name = format!("a{i}");
        let mut asset = node(
            &name,
            PrimType::ASSET,
            &[
                ("width", Value::Int(w)),
                ("height", Value::Int(h)),
                ("kind", kind.clone()),
                ("name", Value::String(name.clone())),
            ],
        );
        if case == "movies" {
            let movie = path.with_file_name(format!("{name}.mov"));
            std::fs::copy(path.with_file_name("sample.mov"), &movie).unwrap();
            let original = std::path::absolute(movie).unwrap();
            for (key, value) in [
                (
                    "file:original",
                    Value::String(original.to_string_lossy().into_owned()),
                ),
                ("duration", length.clone()),
                ("frame_rate", Value::FrameRate(rate)),
                ("has_video", Value::Bool(true)),
                ("is_still", Value::Bool(false)),
            ] {
                asset
                    .spec
                    .attrs
                    .insert(key.into(), AttrSpec::with_value(value));
            }
        } else {
            let color = Value::Color([i as f64 / count as f64, 0.25, 0.75, 1.]);
            asset
                .spec
                .attrs
                .insert("solid_color".into(), AttrSpec::with_value(color));
        }
        let source = bae_model::PrimPath::new(&format!("/assets/{name}")).unwrap();
        let mut layer = node(
            &format!("layer{i}"),
            PrimType::LAYER,
            &[
                ("kind", kind),
                ("source", Value::PrimRef(source)),
                ("out_point", length.clone()),
            ],
        );
        if case == "movies" {
            // A sequence of cuts. All 73 long sources are in the project,
            // each drawn over its own part of the timeline.
            let cut = |i| Value::Time(Time::from_seconds(600. * i as f64 / count as f64));
            for (key, value) in [
                ("in_point", cut(i)),
                ("out_point", cut(i + 1)),
                ("start_time", cut(i)),
            ] {
                layer
                    .spec
                    .attrs
                    .insert(key.into(), AttrSpec::with_value(value));
            }
        }
        let mut opacity = AttrSpec::default();
        for j in 0..if case == "keys" { 10000 } else { 2 } {
            let time = rate.frame_to_time(if case == "keys" { j } else { j * 100 });
            opacity
                .keyframes
                .insert(time, Keyframe::linear(Value::Float(40. + (j % 60) as f64)));
        }
        layer.spec.attrs.insert(
            names::encode_names(&["ADBE Transform Group", "ADBE Opacity"]).into(),
            opacity,
        );
        if case == "paint" {
            layer.children.push(paint());
        }
        if case == "state" {
            // Exercise the state read, model transaction and incremental
            // save baseline with 505 MiB of real sdat payloads.
            let effects = (0..32)
                .map(|k| {
                    node(
                        &format!("fx{k}"),
                        PrimType::EFFECT,
                        &[
                            ("match_name", Value::String("ADBE Slider Control".into())),
                            ("name", Value::String("Slider".into())),
                            ("enabled", Value::Bool(false)),
                            (
                                bae_model::effect::STATE_ATTR,
                                Value::Bytes(vec![k; (505 << 20) / 32].into()),
                            ),
                        ],
                    )
                })
                .collect();
            layer.children.push(group("effects", effects));
        }
        assets.push(asset);
        layers.push(layer);
    }
    comp.children.push(group("layers", layers));
    doc.prims = vec![group("assets", assets), group("comps", vec![comp])];
    let mut bytes = aep::encode(&doc, &|m: &str| {
        bae_effects::get(m).map(|fx| fx.registered_def())
    })
    .unwrap();
    if matches!(case, "opaque" | "state") {
        // Match file sizes with one opaque RIFX leaf. In the control it
        // accounts for almost the entire file.
        let end = 8 + u32::from_be_bytes(bytes[4..8].try_into().unwrap()) as usize;
        let trailer = bytes.split_off(end);
        let size = ((506 << 20) - trailer.len()) & !1;
        let payload = size - end - 8;
        assert_eq!(payload % 2, 0);
        bytes[4..8].copy_from_slice(&((size - 8) as u32).to_be_bytes());
        bytes.extend(b"data");
        bytes.extend((payload as u32).to_be_bytes());
        bytes.resize(size, 0x55);
        bytes.extend(trailer);
    }
    println!(
        "case={case} bytes={} layers={count} size={w}x{h}",
        bytes.len()
    );
    let inventory = aep::Inventory::measure(&bytes).unwrap();
    let counts = serde_json::to_value(inventory).unwrap();
    println!("{counts}");
    if case == "state" {
        assert_eq!(counts["effect_state_bytes"], 505 << 20);
    }
    std::fs::write(path, bytes).unwrap();
}

fn measure(phase: &str, work: impl FnOnce()) -> u64 {
    let start = Instant::now();

    let peaks = std::thread::scope(|scope| {
        let (finish, stop) = std::sync::mpsc::channel::<()>();
        let sample = scope.spawn(move || {
            let mut peaks = [0; 5];
            let mut last = false;
            let mut at_ten = false;
            loop {
                let ram = bae_media::memory::preview_ram().bytes() + bae_media::pictures::bytes();
                let rss = bae_platform::memory::resident_bytes().unwrap_or_default();
                if phase == "idle" && !at_ten && start.elapsed() >= Duration::from_secs(10) {
                    println!(
                        "idle_ms={} idle_MiB={}",
                        start.elapsed().as_millis(),
                        rss >> 20
                    );
                    at_ten = true;
                }
                let gpu = bae_media::memory::gpu_memory().map_or(0, |m| m.used);
                let spill = bae_gpu::in_computers_memory();
                for (peak, n) in
                    peaks
                        .iter_mut()
                        .zip([rss, rss.saturating_sub(ram), ram, gpu, spill])
                {
                    *peak = n.max(*peak);
                }
                if last {
                    break peaks;
                }
                last = !matches!(
                    stop.recv_timeout(Duration::from_millis(10)),
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout)
                );
            }
        });

        work();
        drop(finish);
        sample.join().unwrap()
    });
    let [rss, rest, cache, gpu, spill] = peaks.map(|n| n >> 20);
    let end = bae_platform::memory::resident_bytes().unwrap() >> 20;
    println!(
        "phase={phase} ms={} peak_MiB={rss} end_MiB={end} rest_MiB={rest} cache_MiB={cache} card_MiB={gpu} shared_MiB={spill}",
        start.elapsed().as_millis()
    );
    rss
}

#[test]
#[ignore = "measure BAE_MEMORY_PROJECT"]
fn profile_case() {
    let path = path();
    let case = path.file_stem().unwrap().to_str().unwrap();
    bae_media::memory::watch(); let _log = if case=="movies" {
        bae_platform::logging::init(&bae_platform::logging::LogOptions {
            filter: Some("info,bae_ui_motion=debug,bae_media=debug".into()), ..Default::default()
        }).ok()
    } else {None};
    let mut app = Gui::new();
    assert!(app.with_gpu());
    let registry = Arc::new(bae_gpu::viewport::ViewportTextureRegistry::new());
    app.app.insert_resource(registry.clone());
    let mut h = gui_with(app);
    let before = bae_platform::memory::resident_bytes().unwrap() >> 20;
    println!("case={case} before_MiB={before}");
    if case=="movies" {
        let file=path.with_file_name("a0.mov");
        for reader in bae_media::builtin_formats() {
            if reader.id()=="quicktime-animation" {
                let read=reader.open(&file).and_then(|mut video|video.decode_cpu(&bae_media::FrameRequest::new(0)));
                println!("reader={} decoded={:?}",reader.id(),read.map(|_|true));
            }
        }
    }
    
    let opened = measure("open", || {
        h.state_mut().dispatch(Invocation::with_params(
            ids::OPEN_PROJECT,
            serde_json::json!({"path": path}),
        ));
    });
    let opened_at = Instant::now();
    let stage = h.state().stage();
    let comp = bae_motion::query::comps(stage).into_iter().next().unwrap();
    let info = bae_motion::query::comp_info(stage, &comp).unwrap();
    h.state().session().lock().open_comp(&info.path);
    measure("idle", || {
        settle(&mut h);
        if case == "movies" {
            key(&mut h, Modifiers::NONE, Key::Escape);
        }
        while opened_at.elapsed() < Duration::from_secs(10) + Duration::from_millis(100)
            || (case != "movies" && super::project_playback::picture(&h, &registry).is_none())
        {
            assert!(opened_at.elapsed() < Duration::from_secs(120), "no preview");
            frame(&mut h);
            std::thread::sleep(Duration::from_millis(16));
        }
    });
    let stage = h.state().stage();
    let (mut keys, mut strokes, mut layers) = (0usize, 0usize, 0usize);
    for path in stage.traverse() {
        let p = stage.prim(&path).unwrap();
        layers += usize::from(p.is_a(&PrimType::LAYER));
        strokes += usize::from(p.is_a(&PrimType::PAINT_STROKE));
        for attr in p.attr_names() {
            keys += p.attr(attr).unwrap().keyframes.len();
        }
    }
    println!("keys={keys} strokes={strokes} layers={layers}");
    match case {
        "keys" => assert!(keys >= 100000),
        "paint" => assert_eq!(strokes, 512),
        "layers" => assert_eq!(layers, 1200),
        "movies" => {
            assert_eq!(layers, 73);
            let mut found = 0;
            for path in stage.traverse() {
                let p = stage.prim(&path).unwrap();
                if let Some(name) = p.value("file:original").and_then(Value::as_str)
                    && std::path::Path::new(name).is_file()
                {
                    found += 1;
                }
            }
            println!(
                "movies_found={found} first_picture={}",
                super::project_playback::picture(&h, &registry).is_some()
            );
        }
        _ => {}
    }
    measure("scrub", || {
        for i in 0..24 {
            h.state()
                .session()
                .lock()
                .set_time(&info, info.frame_rate.frame_to_time((i * 13) % 59));
            frame(&mut h);
            std::thread::sleep(Duration::from_millis(16));
        }
    });
    let mut played = false;
    measure("play", || {
        for _ in 0..5 {
            if h.state().is_playing() {
                break;
            }
            key(&mut h, Modifiers::NONE, Key::Escape);
            key(&mut h, Modifiers::NONE, Key::Space);
        }
        assert!(h.state().is_playing());
        let start = Instant::now();
        let mut changes = 0;
        let mut shown = 0;
        let mut last = super::project_playback::picture(&h, &registry);
        let mut costs = Vec::new();
        let refresh = Duration::from_secs_f64(1.0 / 60.0);
        let mut next = start;
        while start.elapsed() < Duration::from_secs(30) {
            next = (next + refresh).max(Instant::now());
            std::thread::sleep(next.saturating_duration_since(Instant::now()));
            h.state().session().lock().set_preview_refresh(Some(60000));
            let before = h.state().now();
            let drawing = Instant::now();
            frame(&mut h);
            costs.push(drawing.elapsed().as_micros());
            if std::env::var_os("BAE_MEMORY_SIM").is_some() {
                assert_eq!(bae_media::memory::preview_limit(), bae_media::memory::PreviewLimit::Normal);
            }

            changes += usize::from(h.state().now() != before);
            let seen = super::project_playback::picture(&h, &registry);
            if seen.is_some() && seen != last {
                last = seen;
                shown += 1;
            }
        }
        costs.sort_unstable();
        let n = costs.len();
        println!(
            "playhead_changes={changes} shown={shown} ui_frames={n} ui_p50_us={} ui_p95_us={}",
            costs[n / 2],
            costs[95 * n / 100]
        );
        played = changes > 0 && last.is_some();
    });
    assert!(played, "no moving playhead with a preview picture");
    if matches!(case, "opaque" | "state") {
        assert!(opened <= 6 * 506 + 1024);
    }
    if case == "state" {
        let dir = tempfile::tempdir().unwrap();
        let backup = dir.path().join("auto.bae");
        measure("native_copy", || h.state().doc.save_copy(&backup).unwrap());
        drop(h);
        let reopened = bae_model::Project::open(&backup).unwrap();
        let mut states = Vec::new();
        for path in reopened.stage.traverse() {
            let p = reopened.stage.prim(&path).unwrap();
            if let Some(Value::Bytes(blob)) = p.value(bae_model::effect::STATE_ATTR) {
                assert_eq!(blob.len(), (505 << 20) / 32);
                assert!(blob.iter().all(|&b| b == blob[0]));
                states.push(blob[0]);
            }
        }
        states.sort_unstable();
        assert_eq!(states, (0..32).collect::<Vec<_>>());
        println!("native_copy_states={}", states.len());
    }
    if case == "opaque" {
        assert!(
            opened.saturating_sub(before) < 950,
            "a second copy of the input"
        );
    }
}
