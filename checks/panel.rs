use super::*;
use bae_model::FrameRate;
use bae_ui::{Workbench, WorkbenchContext};
use std::time::Instant;
#[test]
fn panel_switch_3653() {
    bae_platform::record_launches();
    let mut modules = AppBuilder::new();
    modules
        .add_module(bae_effects::EffectsModule)
        .add_module(bae_ui::UiModule)
        .add_module(crate::MotionUiModule);

    let folder = tempfile::tempdir().unwrap();
    let fixture = std::env::var_os("RUNNER3653").map(std::path::PathBuf::from);
    let mut param = "param:0001".to_string();
    if let Some(exe) = fixture.as_ref() {
        let dst = folder
            .path()
            .join("TakesMemory.plugin/Contents/MacOS/TakesMemory");
        std::fs::create_dir_all(dst.parent().unwrap()).unwrap();
        std::fs::copy(exe.with_file_name("examples/libtakes_memory.so"), dst).unwrap();
        let registries = bae_plugin::AppEffectRegistries {
            definitions: modules.registry(),
            effects: modules.registry(),
        };
        let result = bae_aex::catalog::register_installed(
            &registries,
            &bae_plugin::Notices::default(),
            exe,
            &bae_aex::catalog::CacheFile::new(folder.path().join("cache.json")),
            &[folder.path().to_path_buf()],
            bae_app::PendingRegistrations::start().1,
            false,
        );
        assert_eq!(result.effects, 1, "{:?}", result.problems);
        param = bae_model::effect::param_attr(
            registries
                .definitions
                .get(&bae_render::effect::registry_id("BAE Takes Memory"))
                .unwrap()
                .params[0]
                .id,
        );
    }
    let mut app = modules.build();
    let registry = std::sync::Arc::new(bae_gpu::viewport::ViewportTextureRegistry::new());
    if let Some(gpu) = bae_gpu::testing::shared_context() {
        app.insert_resource(gpu);
        app.insert_resource(registry.clone());
    }
    let menus = app.registry::<bae_ui::MenuItemSpec>();
    let generation = std::cell::Cell::new(0_u64);
    let (tx, rx) = std::sync::mpsc::channel::<(String, std::time::Duration)>();
    app.insert_resource(tx);
    let mut wb = Workbench::new(&mut app, Default::default());
    let ctx = bae_ui::testing::ctx_with_fonts();
    let session = app.resource::<SharedSession>().unwrap().clone();
    let mut scene = bae_render::fixture::SceneBuilder::new();
    let n = std::env::var("COMPS").unwrap().parse::<usize>().unwrap();
    let start = Instant::now();

    let assets = (0..40)
        .map(|j| {
            scene
                .solid_asset(&format!("tile{j}"), [0.2, 0.3, 0.4, 1.], 32, 32)
                .unwrap()
        })
        .collect::<Vec<_>>();
    let comps = (0..n)
        .map(|i| {
            scene
                .comp(
                    &format!("C{i}"),
                    320,
                    180,
                    FrameRate::FPS_24,
                    Time::from_seconds(10.),
                )
                .unwrap()
        })
        .collect::<Vec<_>>();
    for (i, c) in comps.iter().enumerate() {
        if i == 0 {
            let mut s = session.lock();
            s.open_comp(c);
            s.selected_items = vec![c.clone()];
        }
        for (j, a) in assets.iter().enumerate() {
            let nested = j == 0 && i % 4 != 3 && i + 1 < n;
            let l = if nested {
                scene.layer(c, "L0", "pre_comp", Some(&comps[i + 1]))
            } else {
                scene.layer(c, &format!("L{j}"), "solid", Some(a))
            }
            .unwrap();
            if i == 0 && j == 1 {
                session.lock().selected_layers = vec![l.clone()];
            }
            scene
                .set(
                    &l,
                    "transform:position",
                    Value::Vec3([(j % 8 * 32 + 15) as f64, (j / 8 * 32 + 15) as f64, 0.]),
                )
                .unwrap();
            scene
                .expression(&l, "transform:rotation", "time * 20")
                .unwrap();
            scene.prim(&format!("{l}/effects"), "Folder").unwrap();
            for k in 0..2 {
                let f = scene.prim(&format!("{l}/effects/fx{k}"), "Effect").unwrap();
                scene
                    .set(
                        &f,
                        "match_name",
                        Value::String("BAE Takes Memory".to_owned()),
                    )
                    .unwrap();
                scene.set(&f, "enabled", Value::Bool(true)).unwrap();
                scene.set(&f, &param, Value::Int(0)).unwrap();
            }
        }
        if i % 50 == 0 {
            eprintln!("BUILD {i} {:?}", start.elapsed());
        }
    }
    let stage = scene.into_stage();
    let rev = stage.revision();
    let author = AuthorId::system();
    let cx = WorkbenchContext {
        stage: &stage,
        author: &author,
        resources: app.resources(),
        title: "Panel switch",
        dirty: false,
    };
    let frame = |wb: &mut Workbench, label: &str, events: Vec<Event>| {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1920., 1080.))),
            events,
            ..Default::default()
        };
        bae_model::Metrics3653::reset(label == "trace");
        let now = Instant::now();
        session.keep_sound();
        {
            let mut s = session.lock();
            s.sync_playback(&stage);
            s.tick(Instant::now());
        }
        let mut out = ctx.run_ui(raw, |ui| {
            let _ = wb.ui(ui, &cx, |_| {});
        });
        let before_menu = now.elapsed().as_micros();
        generation.set(generation.get() + 1);
        let menu = bae_ui::menu::MenuContext::new(&stage, app.resources(), wb.active_workspace())
            .with_focused(wb.focused_panel().map(|p| p.as_str()))
            .with_generation(generation.get());
        for entry in menus.snapshot().iter() {
            let spec = entry.item();
            let _ = std::hint::black_box((
                spec.is_enabled(&menu),
                spec.is_checked(&menu),
                spec.label(&menu),
            ));
        }
        let elapsed = now.elapsed().as_micros();
        let data = bae_model::Metrics3653::end();
        let panels = rx
            .try_iter()
            .map(|(p, d)| format!("{}:{}", p, d.as_micros()))
            .collect::<Vec<_>>();
        println!(
            "SWITCH {n} {label} {elapsed} {data:?} {}",
            format!("menu:{} {}", elapsed - before_menu, panels.join(" "))
        );
        for e in registry.snapshot() {
            if e.texture.is_some() && e.display_handle.is_none() {
                registry.set_display_handle(e.id, Some(e.id.raw()));
            }
        }
        out.textures_delta.clear();
        elapsed
    };
    for _ in 0..6 {
        frame(&mut wb, "warm", vec![]);
    }
    for _ in 0..150 {
        if registry
            .snapshot()
            .iter()
            .any(|e| e.display_handle.is_some())
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(40));
        frame(&mut wb, "warm", vec![]);
    }
    println!(
        "CONTEXT gpu={} fixture={} menu={}",
        registry
            .snapshot()
            .iter()
            .any(|e| e.display_handle.is_some()),
        fixture.is_some(),
        menus.len()
    );

    let mut worst = 0;
    for target in [
        "effect_controls",
        "properties",
        "align",
        "properties",
        "project",
    ] {
        let id = wb.dock().frame_of(&target.into()).unwrap();
        let tabs = wb.dock().tab_rects(&ctx, id);
        let slot = wb
            .dock()
            .frame(id)
            .unwrap()
            .tabs
            .iter()
            .position(|p| p.as_str() == target)
            .unwrap();
        let pos = tabs.iter().find(|(i, _)| *i == slot).unwrap().1.center();
        println!("TARGET {target} {pos:?}");
        for (label, events) in [
            ("move", vec![Event::PointerMoved(pos)]),
            (
                "down",
                vec![Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                }],
            ),
            (
                "up",
                vec![Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Default::default(),
                }],
            ),
            ("after", vec![]),
            ("idle", vec![]),
        ] {
            worst = worst.max(frame(&mut wb, label, events));
        }
        assert_eq!(
            wb.dock()
                .frame(id)
                .unwrap()
                .active_panel()
                .unwrap()
                .as_str(),
            target
        );
        assert_eq!(stage.revision(), rev);
        assert_eq!(session.lock().active_time(), Time::ZERO);
        if target == "project" {
            frame(&mut wb, "trace", vec![]);
        }
    }
    wb.take_out_panel(&"properties".into());
    wb.open_panel("properties".into());
    frame(&mut wb, "trace", vec![]);
    println!("WORST {n} {worst}");
}

#[test]
fn play_three_3709() {
    use bae_anim::{Evaluator, counts3709};
    bae_platform::record_launches();
    let mut m = AppBuilder::new();
    m.add_module(bae_effects::EffectsModule)
        .add_module(bae_ui::UiModule)
        .add_module(crate::MotionUiModule);
    let mut app = m.build();
    let (tx, rx) = std::sync::mpsc::channel::<(String, std::time::Duration)>();
    app.insert_resource(tx);
    let mut wb = Workbench::new(&mut app, Default::default());
    wb.open_panel("effect_controls".into());
    wb.take_out_panel(&"composition".into());
    let ctx = bae_ui::testing::ctx_with_fonts();
    let session = app.resource::<SharedSession>().unwrap().clone();
    let mut scene = bae_render::fixture::SceneBuilder::new();
    let c = scene
        .comp(
            "Play",
            1920,
            1080,
            FrameRate::FPS_24,
            Time::from_seconds(10.),
        )
        .unwrap();
    let a = scene
        .solid_asset("tile", [0.1, 0.2, 0.3, 1.], 32, 32)
        .unwrap();
    session.lock().open_comp(&c);
    for j in 0..200 {
        let l = scene
            .layer(&c, &format!("L{j}"), "solid", Some(&a))
            .unwrap();
        if j == 0 {
            session.lock().selected_layers = vec![l.clone()];
            scene.prim(&format!("{l}/effects"), "Folder").unwrap();
            let f = scene
                .prim(&format!("{l}/effects/slider"), "Effect")
                .unwrap();
            scene
                .set(
                    &f,
                    "match_name",
                    Value::String("ADBE Slider Control".into()),
                )
                .unwrap();
            scene
                .set(&f, "name", Value::String("Amount".into()))
                .unwrap();
            scene.set(&f, "enabled", Value::Bool(true)).unwrap();
            scene.set(&f, "param:0001", Value::Float(24.)).unwrap();
            scene.expression(&f, "param:0001", "value * 2").unwrap();
        } else {
            let src = match j % 4 {
                0 => "thisComp.width / 2",
                1 => "thisComp.layer('L0').effect('Amount')(1).value * 2",
                2 => "Math.sin(time) * 10",
                _ => "linear(time,0,4,0,90)",
            };
            scene.expression(&l, "transform:rotation", src).unwrap();
        }
    }
    let stage = scene.into_stage();
    let info = query::comp_info(&stage, &c).unwrap();
    let author = AuthorId::system();
    let cx = WorkbenchContext {
        stage: &stage,
        author: &author,
        resources: app.resources(),
        title: "Play",
        dirty: false,
    };
    let mut preview = Evaluator::new();
    let mut export = Evaluator::new();
    let present = stage.reading_copy();
    let output = stage.reading_copy();
    session.lock().play(&info);
    for j in 0..130 {
        let at = FrameRate::FPS_24.frame_to_time(j);
        session.lock().set_time(&info, at);
        assert!(session.lock().is_playing());
        counts3709();
        let now = Instant::now();
        let (p, _) = preview.evaluate_comp_traced(&present, &c, at).unwrap();
        let a = now.elapsed().as_nanos();
        let ca = counts3709();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1920., 1080.))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            let _ = wb.ui(ui, &cx, |_| {});
        });
        let cb = counts3709();
        let b = rx
            .try_iter()
            .filter(|(p, _)| p == "effect_controls")
            .map(|(_, t)| t.as_nanos())
            .sum::<u128>();
        assert!(b > 0);
        out.textures_delta.clear();
        let now = Instant::now();
        let e = export.evaluate_comp(&output, &c, at).unwrap();
        let d = now.elapsed().as_nanos();
        let cd = counts3709();
        assert!(
            p.errors.is_empty() && e.errors.is_empty(),
            "{:?} {:?}",
            p.errors,
            e.errors
        );
        let x = p
            .layers
            .iter()
            .map(|l| l.transform.rotation.z.to_bits())
            .collect::<Vec<_>>();
        assert_eq!(
            x,
            e.layers
                .iter()
                .map(|l| l.transform.rotation.z.to_bits())
                .collect::<Vec<_>>()
        );
        let hash = x.iter().fold(0u64, |acc, y| acc.rotate_left(5) ^ *y);
        println!("PLAY {j} {a} {ca} {b} {cb} {d} {cd} {hash}");
    }
}
