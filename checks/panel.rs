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
    let (tx, rx) = std::sync::mpsc::channel::<(String, std::time::Duration)>();
    app.insert_resource(tx);
    let mut wb = Workbench::new(&mut app, Default::default());
    let ctx = bae_ui::testing::ctx_with_fonts();
    let session = app.resource::<SharedSession>().unwrap().clone();
    let mut scene = bae_render::fixture::SceneBuilder::new();
    let n = std::env::var("COMPS").unwrap().parse::<usize>().unwrap();
    let start = Instant::now();
    for i in 0..n {
        let c = scene
            .comp(
                &format!("C{i}"),
                1920,
                1080,
                FrameRate::FPS_24,
                Time::from_seconds(10.),
            )
            .unwrap();
        if i == 0 {
            session.lock().open_comp(&c);
        }
        for j in 0..40 {
            let l = scene
                .solid_layer(
                    &c,
                    &format!("L{j}"),
                    [0.2, 0.3, 0.4, 1.],
                    [32, 32],
                    [50. + j as f64, 60.],
                )
                .unwrap();
            scene
                .expression(&l, "transform:rotation", "time * 20")
                .unwrap();
            scene.prim(&format!("{l}/effects"), "Folder").unwrap();
            let f = scene.prim(&format!("{l}/effects/fx"), "Effect").unwrap();
            scene
                .set(
                    &f,
                    "match_name",
                    Value::String(
                        if j % 2 == 0 {
                            "ADBE Fill"
                        } else {
                            "BAE Takes Memory"
                        }
                        .to_owned(),
                    ),
                )
                .unwrap();
            scene.set(&f, "enabled", Value::Bool(true)).unwrap();
            scene.set(&f, "param:0001", Value::Float(0.5)).unwrap();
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
        let elapsed = now.elapsed().as_micros();
        let data = bae_model::Metrics3653::end();
        let panels = rx
            .try_iter()
            .map(|(p, d)| format!("{}:{}", p, d.as_micros()))
            .collect::<Vec<_>>();
        println!("SWITCH {n} {label} {elapsed} {data:?} {}", panels.join(" "));
        out.textures_delta.clear();
        elapsed
    };
    for _ in 0..6 {
        frame(&mut wb, "warm", vec![]);
    }
    let id = wb.dock().frame_of(&"project".into()).unwrap();
    let mut worst = 0;
    for target in ["effect_controls", "project"] {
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
        frame(&mut wb, "trace", vec![]);
    }
    println!("WORST {n} {worst}");
}
