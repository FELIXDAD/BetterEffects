#[test]
fn feedback_ruler_timing() {
    let Some(gpu) = shared_context() else { return };
    let mut h = H::new();
    let registry = Arc::new(ViewportTextureRegistry::new());
    h.resources.insert(gpu);
    h.resources.insert(registry.clone());
    h.resources
        .insert(Arc::new(bae_prefs::PrefsStore::default()));
    h.viewer = CompositionViewer::new(None);
    for _ in 0..200 {
        let solid = h.layer("solid");
        h.run(
            "attr.set_expression",
            json!({"path":solid,"attr":"transform:rotation","source":"time*60"}),
        );
    }
    let info = query::comp_info(&h.stage, &h.comp).unwrap();
    let deadline = crate::tests::hang_deadline();
    while !shows_picture(&h, &registry) {
        register(&registry);
        h.frame(Vec::new(), Modifiers::NONE);
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(4));
    }
    h.session().lock().dragging_time = true;
    h.frame(
        vec![Event::PointerButton {
            pos: egui::pos2(-10., -10.),
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }],
        Modifiers::NONE,
    );
    let mut samples = Vec::new();
    for f in 1..=110 {
        register(&registry);
        h.session()
            .lock()
            .set_time(&info, info.frame_rate.frame_to_time(f));
        let now = Instant::now();
        h.frame(Vec::new(), Modifiers::NONE);
        if f > 10 {
            samples.push(now.elapsed().as_micros());
        }
        std::thread::sleep(Duration::from_millis(8));
    }
    samples.sort_unstable();
    eprintln!("RULER p50_us={} p99_us={}", samples[49], samples[98]);
}
