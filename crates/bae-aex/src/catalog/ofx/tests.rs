use super::*;
use bae_model::{AuthorId, CommandRegistry, PrimPath, Project, Stage, Value};
use bae_render::{EffectParams, IRect, RenderEffect, testing};
use serde_json::json;

#[test]
fn refusal_is_not_a_crash_or_an_invitation_to_retry_at_launch() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("cache.json");
    let path = dir.path().join("effect.ofx");
    let helper = dir.path().join("runner");
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    let describe: Describe = Box::new(move |_, _| {
        seen.fetch_add(1, Ordering::Relaxed);
        Ok(vec![Err("A separate OpenFX licence is required".into())])
    });
    for (index, stamp) in [(1, 41), (1, 41), (2, 42)] {
        let cache = Mutex::new(Cache::open(&file, &helper));
        let (effects, _) = read_file(&cache, &describe, &path, &[], (42, stamp), false, false);
        assert!(effects[0].as_ref().unwrap_err().contains("licence"));
        assert_eq!(calls.load(Ordering::Relaxed), index);
        let mut cache = cache.lock();
        assert!(cache.crashes.is_empty());
        cache.write(&file);
    }
}

#[test]
#[ignore = "requires only the Declined bundle and an unused OFX_SCAN_MARKER"]
fn declined_modules_keep_real_diagnostics_and_launch_only_once() {
    let temp = tempfile::tempdir().unwrap();
    let marker = PathBuf::from(std::env::var_os("OFX_SCAN_MARKER").unwrap());
    for pass in 0..2 {
        let known = Known::with_startup(Arc::new(crate::startup::Startup::new(
            temp.path().join("startup.json"),
        )));
        let registries = AppEffectRegistries {
            definitions: Arc::default(),
            effects: Arc::default(),
        };
        let mut done = Registered::default();
        let names = register(
            &registries,
            &Notices::default(),
            &CacheFile::new(temp.path().join("ae.json")),
            &known,
            &mut done,
            false,
        );
        assert!(names.is_empty());
        let unused = known.unused();
        assert_eq!(unused.len(), 1);
        for expected in [
            "This host is not supported",
            "Separate licence required",
            "GPU rendering required",
        ] {
            assert!(unused[0].why.contains(expected), "{}", unused[0].why);
        }
        eprintln!("scan {pass} {}", unused[0].why);
        assert_eq!(std::fs::read(&marker).unwrap(), b"x");
        // Even a forced rescan with an empty index must honour a per-file
        // disable. No new description or failed startup is recorded.
        let startup = known.startup.as_ref().unwrap();
        let mut rows = startup.rows();
        assert_eq!(rows.len(), 1);
        rows[0].enabled = false;
        startup.save(&rows).unwrap();
        startup.begin();
        let mut skipped = Registered::default();
        let empty = temp.path().join("fresh/ae.json");
        assert!(
            register(
                &registries,
                &Notices::default(),
                &CacheFile::new(empty),
                &known,
                &mut skipped,
                true,
            )
            .is_empty()
        );
        assert!(skipped.problems.is_empty());
        assert_eq!(startup.disabled().len(), 1);
        assert_eq!(std::fs::read(&marker).unwrap(), b"x");
        rows[0].enabled = true;
        startup.save(&rows).unwrap();
    }
}

#[test]
#[ignore = "OFX_PLUGIN_PATH must contain only the ASWF Basic example"]
fn installed_gain_survives_save_as_and_renders_in_the_graph() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let cache = CacheFile::new(dir.join("ae.json"));
    let scan = || {
        let known = Known::with_startup(Arc::new(crate::startup::Startup::new(
            dir.join("startup.json"),
        )));
        let registries = AppEffectRegistries {
            definitions: Arc::default(),
            effects: Arc::default(),
        };
        let mut done = Registered::default();
        let names = register(
            &registries,
            &Notices::default(),
            &cache,
            &known,
            &mut done,
            false,
        );
        assert_eq!(names.len(), 1, "{:?}", done.problems);
        let id = registry_id(&names[0]);
        let def = registries.definitions.get(&id).unwrap();
        let effect = registries.effects.get(&id).unwrap();
        (registries, def, effect)
    };
    let (registry, def, _) = scan();
    assert_eq!(def.category, "OpenFX/Examples");
    let warm_file = dir.join("ofx-plugins.json");
    let written = std::fs::metadata(&warm_file).unwrap().modified().unwrap();
    let scale = def
        .params
        .iter()
        .find(|p| p.match_name.as_deref() == Some("scale"))
        .unwrap()
        .id;
    let key = bae_model::effect::param_attr(scale);
    let mut reg = CommandRegistry::with_builtins();
    bae_motion::register_commands(&mut reg);
    bae_motion::effect::register_effect_commands(&mut reg, registry.definitions);
    let author = AuthorId::new("user:test").unwrap();
    let mut stage = Stage::new();
    let mut run = |id: &str, params| reg.execute(&mut stage, &author, id, params).unwrap().output;
    let comp = run("comp.create", json!({"width":640,"height":360}));
    let layer = run(
        "layer.create",
        json!({"kind":"solid","size":[640,360],"color":[0.8,0.4,0.2,1.],"comp":comp["path"]}),
    );
    let out = run(
        "effect.apply",
        json!({"layers":[layer["path"]],"match_name":def.match_name}),
    );
    let path = PrimPath::new(out["effects"][0].as_str().unwrap()).unwrap();
    run(
        "attr.set",
        json!({"path":path,"attr":key,"value":Value::Float(0.5)}),
    );
    for (time, value) in [(0, 0.5), (bae_model::Time::FLICKS_PER_SECOND, 1.)] {
        run(
            "key.set",
            json!({"path":path,"attr":key,"time":time,"keyframe":{"value":Value::Float(value)}}),
        );
    }
    // Simulate opaque data from a newer version unavailable in either editor.
    let opaque = Value::Bytes(vec![0, 127, 128, 255].into());
    run(
        "attr.set",
        json!({"path":path,"attr":"param:4000000000","value":opaque}),
    );
    if let Some(dir) = std::env::var_os("OFX_PROOFS") {
        std::fs::write(PathBuf::from(dir).join("comp.json"), comp.to_string()).unwrap();
    }
    let original = dir.join("ofx.bae");
    let saved = dir.join("resaved.bae");
    Project::from_stage(stage).save_as(&original).unwrap();
    if let Some(editor) = std::env::var_os("OFX_RESAVE") {
        assert!(
            std::process::Command::new("python3")
                .arg(editor)
                .arg(&original)
                .arg(&saved)
                .status()
                .unwrap()
                .success()
        );
        eprintln!("Save As in the previous release completed");
    } else {
        Project::open(&original).unwrap().save_as(&saved).unwrap();
    }
    let stage = Project::open(&saved).unwrap().stage;
    let p = stage.prim(&path).unwrap();
    let plugin = def.plugin.as_ref().unwrap();
    for (k, v) in [
        ("match_name", &def.match_name[..]),
        ("plugin:id", &plugin.id),
        ("plugin:version", &plugin.version),
        (&format!("ofx:name:{scale}"), "scale"),
    ] {
        assert_eq!(p.value(k).and_then(Value::as_str), Some(v), "{k}");
    }
    let value = p.value(&key).unwrap();
    assert_eq!(value, &Value::Float(0.5));
    assert_eq!(p.value("param:4000000000"), Some(&opaque));
    let keys = bae_motion::query::attr_spec(&stage, &path, &key).unwrap();
    assert_eq!(keys.keyframes.len(), 2);
    assert_eq!(
        keys.keyframes.values().last().unwrap().value,
        Value::Float(1.)
    );
    let (_, loaded, effect) = scan();
    assert_eq!(
        std::fs::metadata(&warm_file).unwrap().modified().unwrap(),
        written
    );
    assert_eq!(loaded, def);
    let instance = RenderEffect {
        path,
        effect: def.match_name.clone(),
        enabled: true,
        params: vec![(scale, value.clone())],
    };
    let gpu =
        bae_gpu::testing::shared_context().expect("requires a GPU or Vulkan software adapter");
    let input = testing::upload(
        &gpu,
        IRect::new(0, 0, 64, 64),
        1.,
        &vec![[0.8, 0.4, 0.2, 1.]; 4096],
    )
    .unwrap();
    let params = EffectParams::new(&instance);
    let out = testing::render_effect(&gpu, &*effect, &params, &input, input.rect).unwrap();
    let pixels = testing::read_pixels(&gpu, &out).unwrap();
    eprintln!("rendered {:?}, {} pixels", pixels[0], pixels.len());
    for pixel in pixels {
        for (v, want) in pixel.into_iter().zip([0.2, 0.1, 0.05, 0.5]) {
            assert!((v - want).abs() < 0.008, "{pixel:?}");
        }
    }
}

#[test]
#[ignore = "requires OpenCL.ofx and DrawSuite.ofx bundles plus the OpenCL ICD"]
fn opencl_external_frame_and_registered_draw_handles() {
    let dir = tempfile::tempdir().unwrap();
    let known = Known::with_startup(Arc::new(crate::startup::Startup::new(
        dir.path().join("startup.json"),
    )));
    let registries = AppEffectRegistries {
        definitions: Arc::default(),
        effects: Arc::default(),
    };
    let mut done = Registered::default();
    let cache = CacheFile::new(dir.path().join("ae.json"));
    let names = register(
        &registries,
        &Notices::default(),
        &cache,
        &known,
        &mut done,
        false,
    );
    assert_eq!(names.len(), 2, "{:?}", done.problems);
    let gpu_name = names.iter().find(|s| s.contains("tests.opencl")).unwrap();
    let id = registry_id(gpu_name);
    let def = registries.definitions.get(&id).unwrap();
    assert!(def.gpu);
    let registered = registries.effects.get(&id).unwrap();
    let mut commands = CommandRegistry::with_builtins();
    bae_motion::register_commands(&mut commands);
    bae_motion::effect::register_effect_commands(&mut commands, registries.definitions.clone());
    let author = AuthorId::new("user:test").unwrap();
    let mut stage = Stage::new();
    let comp = commands
        .execute(
            &mut stage,
            &author,
            "comp.create",
            json!({"width":640,"height":360}),
        )
        .unwrap()
        .output;
    commands.execute(&mut stage,&author,"layer.create",json!({"kind":"solid","size":[640,360],"color":[0.18,0.27,0.46,1.],"comp":comp["path"]})).unwrap();
    if let Some(dir) = std::env::var_os("OFX_PROOFS") {
        Project::from_stage(stage)
            .save_as(PathBuf::from(dir).join("ofx.bae"))
            .unwrap();
    }
    let instance = RenderEffect {
        path: PrimPath::new("/test").unwrap(),
        effect: gpu_name.clone(),
        enabled: true,
        params: vec![],
    };
    let gpu =
        bae_gpu::testing::shared_context().expect("requires a Vulkan device or software adapter");
    let samples = (0..35)
        .map(|k| [k as f32 / 64., 0.25, 0.125, 0.5])
        .collect::<Vec<_>>();
    let image = testing::upload(&gpu, IRect::new(0, 0, 7, 5), 1., &samples).unwrap();
    let out = testing::render_effect(
        &gpu,
        &*registered,
        &EffectParams::new(&instance),
        &image,
        image.rect,
    )
    .unwrap();
    let result = testing::read_pixels(&gpu, &out).unwrap();
    assert_eq!(result.len(), samples.len());
    for (i, pixel) in result.iter().enumerate() {
        // The first texel written by the OpenCL command is the bottom-left one.
        let expected = if i == 28 {
            [0.75, 0.5, 0.25, 1.]
        } else {
            samples[i]
        };
        for (&v, want) in pixel.iter().zip(expected) {
            assert!((v - want).abs() < 0.003, "{i}: {pixel:?}");
        }
    }
    assert_eq!(
        register(
            &registries,
            &Notices::default(),
            &cache,
            &known,
            &mut done,
            false
        ),
        names
    );
    assert_eq!(done.effects, 2);
}

#[cfg(any(target_os = "linux", windows))]
#[test]
#[ignore = "requires an external-memory-capable adapter and a matching CUDA or OpenCL driver"]
fn resident_device_plugin_round_trip() {
    use bae_aex_host::ipc::{Depth, Frame, FrameContext, FrameLayout, FrameTime, LayerInfo, Rect};
    use bae_gpu::{external::transfer_frame, wgpu};
    let plugin = std::env::var_os("BAE_OFX_DEVICE_TEST").expect("path to the GPU-only fixture");
    let path = PathBuf::from(plugin);
    let mut runner = Runner::start_for(&helper().unwrap(), &path).unwrap();
    let info = runner.load(&path, 0).unwrap();
    assert!(info.caps.gpu_render_f32);
    let f = Frame {
        width: 7,
        height: 5,
        origin: [0; 2],
        depth: Depth::Float,
        scale: 1.,
        output: Rect::sized(7, 5),
        asked: None,
        linear: false,
        layer: LayerInfo {
            start: 0.,
            in_point: 0.,
            out_point: 1.,
            duration: 1.,
            stretch: 1.,
            pixel_aspect: 1.,
            draft: false,
            adjustment: false,
            three_d: false,
            solid: false,
            bounds: [0., 0., 7., 5.],
            comp_background: [0.; 3],
            to_world: None,
            kind: Default::default(),
            id: 1,
        },
    };
    let ctx = FrameContext {
        native_rgba: true,
        ..Default::default()
    };
    let at = FrameTime {
        time: 0,
        step: 1,
        scale: 30,
    };
    let comp = Default::default();
    runner.bounds(1, at, &[], f, &comp, &ctx).unwrap();
    let gpu = bae_gpu::testing::shared_context().unwrap();
    let layout = FrameLayout::new(&f, &[]).for_transport(true);
    let host = runner.frame_memory(layout.len).unwrap();
    let frame = gpu.export_device_frame(host.len as u64).unwrap();
    let mut wrong = frame.adapter;
    wrong[3] ^= 0x80;
    assert!(
        !runner
            .share_device_frame(&frame.file, frame.allocation, host.len as u64, wrong)
            .unwrap()
    );
    assert!(
        runner
            .share_device_frame(
                &frame.file,
                frame.allocation,
                host.len as u64,
                frame.adapter
            )
            .unwrap(),
        "the test requires a real device import, mapped host pages do not count"
    );
    // SAFETY: the editor holds these disjoint mapping regions until render.
    unsafe { host.ptr.write_bytes(0xab, layout.output.end) };
    let mut expected = vec![0u8; f.input_len()];
    for (i, p) in expected.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        *p = (i as f32 * 0.125).to_ne_bytes();
    }
    gpu.queue()
        .write_buffer(&frame.buffer, layout.input.start as u64, &expected);
    gpu.queue().submit([]);
    // SAFETY: the buffer belongs to this GPU. Release it exactly until
    // the plug-in has returned and drained its own queue.
    unsafe { transfer_frame(&gpu, &frame.buffer, true) }.unwrap();
    runner
        .render_in_place(1, at, &[], f, &[], &comp, &ctx)
        .unwrap();
    // SAFETY: the preceding release and reply cover the complete allocation.
    unsafe { transfer_frame(&gpu, &frame.buffer, false) }.unwrap();
    // SAFETY: the reply returned the same mapping. No render is in flight.
    assert!(
        unsafe { std::slice::from_raw_parts(host.ptr, layout.output.end) }
            .iter()
            .all(|v| *v == 0xab)
    );
    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: expected.len() as u64,
        mapped_at_creation: false,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
    });
    let mut encoder = gpu.device().create_command_encoder(&Default::default());
    encoder.copy_buffer_to_buffer(
        &frame.buffer,
        layout.output.start as u64,
        &staging,
        0,
        expected.len() as u64,
    );
    gpu.queue().submit([encoder.finish()]);
    staging
        .slice(..)
        .map_async(wgpu::MapMode::Read, |r| r.unwrap());
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    let view = staging.slice(..).get_mapped_range().unwrap();
    for (dst, v) in expected
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip([0.75f32, 0.5, 0.25, 1.])
    {
        *dst = v.to_ne_bytes();
    }
    for (i, &v) in view.iter().enumerate() {
        assert_eq!(v, expected[i], "device output at byte {i}");
    }
    runner.give_frame_memory_back().unwrap();
}
