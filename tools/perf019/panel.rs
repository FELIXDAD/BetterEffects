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

    let mut app = modules.build();
    let registry = std::sync::Arc::new(bae_gpu::viewport::ViewportTextureRegistry::new());
    if let Some(gpu) = bae_gpu::testing::shared_context() {
        app.insert_resource(gpu);
        app.insert_resource(registry.clone());
    }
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
        let elapsed = now.elapsed().as_micros();
        println!("SWITCH {n} {label} {elapsed}");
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

