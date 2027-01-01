#[test]
fn feedback_ruler_timing() {
    let Some(gpu) = shared_context() else { return };
    let mut h = H::new();
    if cfg!(windows) {
        h.comp = super::path(&h.run("comp.create", json!({"width":160,"height":90}))["path"]);
        h.session().lock().open_comp(&h.comp);
    }
    let registry = Arc::new(ViewportTextureRegistry::new());
    h.resources.insert(gpu);
    h.resources.insert(registry.clone());
    h.resources
        .insert(Arc::new(bae_prefs::PrefsStore::default()));
    h.viewer = CompositionViewer::new(None);
    for i in 0..200 {
        let solid = h.layer("solid");
        h.run(
            "attr.set_expression",
            json!({"path":solid,"attr":"transform:rotation","source":format!("time*60+{i}")}),
        );
    }
    h.select(&[]);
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

    let deadline = Instant::now() + Duration::from_secs(240);
    for lap in 0..2 {
        let drawn = h.viewer.gpu.as_ref().unwrap().playback.frames_rendered();
        let mut times = vec![];
        let mut waits = 0;
        for f in 0..120 {
            let at = info.frame_rate.frame_to_time(f);
            h.session().lock().set_time(&info, at);
            loop {
                register(&registry);
                h.frame(Vec::new(), Modifiers::NONE);
                let pb = &h.viewer.gpu.as_ref().unwrap().playback;
                if pb.shown_time() == Some(at)
                    && pb.shown_viewport()
                        == Some(h.viewer.last_picture.as_ref().unwrap().1.viewport)
                {
                    times.push(Instant::now());
                    break;
                }
                waits += 1;
                assert!(Instant::now() < deadline, "lap={lap} frame={f}");
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        let mut gaps = times
            .windows(2)
            .map(|w| (w[1] - w[0]).as_micros())
            .collect::<Vec<_>>();
        gaps.sort_unstable();
        let renders = h.viewer.gpu.as_ref().unwrap().playback.frames_rendered() - drawn;
        eprintln!(
            "RULER lap={lap} shown={} p50_us={} p95_us={} max_us={} waits={waits} renders={renders}",
            times.len(),
            gaps[59],
            gaps[112],
            gaps[118]
        );
        if lap == 1 {
            assert_eq!(renders, 0);
        }
    }
}
