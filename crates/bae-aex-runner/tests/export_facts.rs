//! First ask in FRAME_SETUP, through a real runner, all the way to three PNGs.
mod install;

use std::sync::Arc;

use bae_media::{FrameRequest, MediaFormats, OpenOptions};
use bae_model::{FrameRate, Value};
use bae_render::effect::LayerDetail;
use bae_render::export::{ExportFormat, ExportJob, ExportSettings, export_frames};
use bae_render::fixture::SceneBuilder;
use bae_render::{AnimEvaluator, RenderRequest, Renderer};

#[test]
fn three_exported_frames_match_sending_facts_from_the_start() {
    let dir = tempfile::tempdir().unwrap();
    let elapsed = dir.path().join("first.txt");
    // SAFETY: this binary has one test. No worker threads have been started.
    unsafe { std::env::set_var("BAE_TEST_REPLAN", &elapsed) };
    let Some(gpu) = bae_gpu::testing::shared_context() else {
        return;
    };
    let plugins = dir.path().join("plugins");
    let name = "BAE Asks Facts";
    install::install_as(&plugins, "asks_facts", "Asks Facts", name);
    let registries = bae_plugin::AppEffectRegistries {
        definitions: Arc::new(bae_app::Registry::default()),
        effects: Arc::new(bae_app::Registry::default()),
    };
    let done = bae_aex::catalog::register_installed(
        &registries,
        &bae_plugin::Notices::default(),
        install::RUNNER.as_ref(),
        &bae_aex::catalog::CacheFile::new(dir.path().join("cache.json")),
        &[plugins],
        bae_app::PendingRegistrations::start().1,
        false,
    );
    assert_eq!(done.effects, 1, "{:?}", done.problems);
    let effect = registries
        .effects
        .get(&bae_render::effect::registry_id(name))
        .unwrap();
    let rate = FrameRate::FPS_30;
    let times: Vec<_> = (0..3).map(|f| (Some(f), rate.frame_to_time(f))).collect();
    let mut scene = SceneBuilder::new();
    let comp = scene
        .comp("facts", 16, 16, rate, rate.frame_to_time(3))
        .unwrap();
    let layer = scene
        .solid_layer(&comp, "solid", [1., 0., 0., 1.], [16, 16], [0., 0.])
        .unwrap();
    scene.set(&layer, "shy", Value::Bool(true)).unwrap();
    let effects = scene.prim(&format!("{layer}/effects"), "Folder").unwrap();
    let fx = scene.prim(&format!("{effects}/ask"), "Effect").unwrap();
    scene
        .set(&fx, "match_name", Value::String(name.into()))
        .unwrap();
    scene.set(&fx, "enabled", Value::Bool(true)).unwrap();

    let export = |folder: &str| {
        // No frame cache crosses from the first export to the reference.
        let mut renderer = Renderer::new(gpu.clone());
        renderer.sync_effects(&registries.effects);
        let path = dir.path().join(folder).join("f_####.png");
        let report = export_frames(
            &mut renderer,
            &mut AnimEvaluator::new(None),
            &ExportJob {
                stage: scene.stage(),
                comp: &comp,
                times: &times,
                rate,
                request: &RenderRequest::default(),
                settings: &ExportSettings::new(ExportFormat::Png, path),
                encoders: None,
                preview: None,
            },
            None,
            &mut |_| {},
        )
        .unwrap();
        assert!(report.failed_effects.is_empty(), "{:?}", report.warnings);
        assert_eq!(report.frames.len(), 3);
        assert_eq!(
            std::fs::read_dir(dir.path().join(folder)).unwrap().count(),
            3
        );
        println!("{folder}: first frame {:?}", report.frames[0].render);
        let mut sequence = MediaFormats::builtin()
            .open(&report.frames[0].file, &OpenOptions::sequence(rate))
            .unwrap();
        let colors = [[0., 1., 0., 1.], [0., 0., 1., 1.], [0., 1., 1., 1.]];
        colors
            .into_iter()
            .enumerate()
            .map(|(index, color)| {
                let frame = sequence
                    .decode_cpu(&FrameRequest::new(index as i64))
                    .unwrap();
                assert_eq!(frame.pixel_f32(8, 8), color, "frame {index}");
                frame.data
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(effect.layer_detail(), LayerDetail::Placement);
    let first = export("on-demand");
    assert_eq!(effect.layer_detail(), LayerDetail::Facts);
    let ns: u64 = std::fs::read_to_string(&elapsed).unwrap().parse().unwrap();
    println!(
        "request to first setup with facts: {:?}",
        std::time::Duration::from_nanos(ns)
    );
    std::fs::remove_file(&elapsed).unwrap();
    assert_eq!(first, export("known"));
    assert!(!elapsed.exists(), "facts were already sent");
}
