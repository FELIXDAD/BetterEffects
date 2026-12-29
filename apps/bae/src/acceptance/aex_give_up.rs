//! How soon AE plug-ins let go of a frame nobody wants any more
//! ([`bae_render::effect::with_frame_dropped`]): a measurement of those installed here.
//!
//! `BAE_SLOW_EFFECTS=S_Halation,S_Glare cargo test -p bae-shell --lib let_go_of -- --ignored --nocapture`

use super::*;
use serde_json::json;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[test]
#[ignore = "a measurement of the plug-ins BAE_SLOW_EFFECTS names, by match name"]
fn a_frame_nobody_wants_is_let_go_of() {
    let names = std::env::var("BAE_SLOW_EFFECTS").expect("BAE_SLOW_EFFECTS");
    let mut gui = Gui::new();
    gui.app
        .insert_resource(bae_platform::AppDirs::resolve().unwrap());
    bae_aex::load_installed(&mut gui.app, true);
    let mut h = gui_with(gui);
    let desktop = (h.state().app).resource::<bae_ui_motion::script_services::Desktop>();
    let (Some(desktop), Some(gpu)) = (desktop, gpu()) else {
        panic!("no graphics card");
    };
    desktop.use_gpu(&gpu);
    let mut script = |source: &str| {
        let params = json!({"source": source, "name": "slow", "time_limit": 120.0});
        let inv = Invocation::with_params(bae_script::RUN_SCRIPT, params);
        let (_, output) = h.state_mut().doc.run_with_output(&inv);
        let report = serde_json::from_value::<bae_script::ScriptReport>(output);
        report.map_or_else(|e| Err(e.to_string()), |r| r.error.map_or(Ok(()), Err))
    };
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("frame.png");
    for name in names.split(',') {
        let made = script(&format!(
            "var c = app.project.items.addComp('{name}', 3840, 2160, 1, 4, 25); \
             c.layers.addSolid([0.1, 0.1, 0.2], 'back', 3840, 2160, 1); \
             var t = c.layers.addText('Abg 27 Abg'); \
             t.property('ADBE Transform Group').property('ADBE Scale').setValue([1200, 1200]); \
             var all = c.layers.addSolid([1, 1, 1], 'all', 3840, 2160, 1); \
             all.adjustmentLayer = true; \
             all.property('ADBE Effect Parade').addProperty('{name}');"
        ));
        if let Err(e) = made {
            println!("{name}: {e}");
            continue;
        }
        // Each at a time of its own: nothing of it is there yet.
        let mut at = 0;
        let mut draw = || {
            at += 1;
            let began = Instant::now();
            let said = script(&format!(
                "for (var i = 1; i <= app.project.numItems; i++) if (app.project.item(i).name === '{name}') \
                 app.project.item(i).saveFrameToPng({at} / 25, new File({}));",
                json!(file)
            ));
            (began.elapsed(), said.err())
        };
        draw();
        let whole = (0..3).map(|_| draw().0).min().unwrap();
        for part in [4, 2] {
            let after = whole / part;
            let ended = (0..3).map(|_| {
                // (The one after a dropped one is drawn whatever comes.)
                draw();
                let began = Instant::now();
                let dropped = Arc::new(move || began.elapsed() >= after);
                let (took, said) = bae_render::effect::with_frame_dropped(dropped, &mut draw);
                (took.saturating_sub(after), said.is_some())
            });
            let ended: Vec<(Duration, bool)> = ended.collect();
            println!(
                "{name}: {:.0} ms a frame; dropped after {:.0}, it ends {:?} ms later",
                whole.as_secs_f64() * 1e3,
                after.as_secs_f64() * 1e3,
                ended
                    .iter()
                    .map(|(t, gave_up)| (
                        t.as_millis(),
                        if *gave_up { "given up" } else { "drawn" }
                    ))
                    .collect::<Vec<_>>()
            );
        }
    }
}
