#[test]
fn feedback_3491_project_reopen() {
    use bae_gpu::WarmUp;
    let gpu = bae_gpu::testing::shared_context().unwrap();
    let mut p = Playing::new(&gpu, FrameRate::FPS_60, 24);
    let _colors = stay_as_in(&p.h.stage);
    let root = tempfile::tempdir().unwrap();
    let mut b = bae_app::AppBuilder::new();
    b.add_module(bae_render::RenderModule)
        .add_module(bae_effects::EffectsModule);
    let mut app = b.build();
    let effects = app.registry::<dyn bae_render::Effect>();
    let any = effects
        .get(&bae_render::effect::registry_id("ADBE Gaussian Blur 2"))
        .unwrap();
    p.h.resources
        .insert(crate::gpu_preview::PreviewEffects(effects.clone()));
    let file = root.path().join("scratch.bae");
    let mut project = bae_model::Project::from_stage(std::mem::take(&mut p.h.stage));
    project.save_as(&file).unwrap();
    p.h.stage = project.stage;
    let range = TimeRange::new(Time::ZERO, p.rate.frame_to_time(24));
    for n in 0..4 {
        if n == 2 {
            effects
                .replace(
                    bae_app::Owner::plugin("vendor"),
                    "vendor.unused".to_owned(),
                    any.clone(),
                )
                .unwrap();
        }
        eprintln!("TABLE generation={}", effects.generation());
        if n > 0 {
            p.worker.stop();
            p.h.stage = bae_model::Project::open(&file).unwrap().stage;
            p.worker = PlaybackPreview::new(gpu.clone(), p.registry.clone());
            p.worker.set_ram_budget(4 << 30);
        }
        let mut prefs = bae_prefs::Preferences::default();
        prefs.set(bae_prefs::keys::DISK_LIMIT_GB, 1);
        let prefs = bae_prefs::PrefsStore::new(prefs);
        let cache = crate::disk_frames::DiskFrames::new(root.path().join("cache"), &prefs);
        cache.assume_slow_renders();
        if n != 3 {
            cache.assume_free_reads();
        }
        cache.run(&gpu).unwrap();
        p.h.resources.insert(cache.clone());
        let until = crate::tests::hang_deadline();
        while !cache.enabled() {
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(2));
        }
        eprintln!(
            "OPEN round={n} files={} revision={} diskrev={}",
            cache.stored(),
            p.h.stage.revision(),
            crate::preview_snapshot::PreviewSnapshot::take(&p.h.stage).disk_revision()
        );
        for f in 0..24 {
            p.settles(f, range);
        }
        std::thread::sleep(Duration::from_millis(400));
        eprintln!(
            "CLOSED round={n} files={} rendered={} read={}",
            cache.stored(),
            p.worker.frames_rendered(),
            cache.reads()
        );
    }
}
