fn feedback_copy_drag() {
    let gpu = bae_gpu::testing::shared_context().unwrap();
    for full in [false, true] {
        let mut p = Playing::new(&gpu, FrameRate::FPS_60, 120);
        let _colors = stay_as_in(&p.h.stage);
        p.resolution = [2, 2];
        if full {
            p.worker.set_ram_budget(24 * 320 * 180 * 4);
            for f in 60..84 {
                p.settles(
                    f,
                    TimeRange::new(p.rate.frame_to_time(f), p.rate.frame_to_time(f + 1)),
                );
            }
            eprintln!(
                "PREFILL cached={} bytes={} budget={}",
                p.worker.cached_in_ram(),
                p.worker.ram_bytes(),
                p.worker.ram_budget()
            );
            assert_eq!(p.worker.ram_bytes(), p.worker.ram_budget());
        }
        let deadline = crate::tests::hang_deadline();
        p.h.session().lock().dragging_time = true;
        crate::playback::LAG_COPY.store(40, std::sync::atomic::Ordering::Relaxed);
        let mut times = Vec::new();
        let mut peak = 0;
        for f in 0..24 {
            while !p.shows_parked(f) {
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(1));
            }
            times.push(Instant::now());
            peak = peak.max(
                gpu.device()
                    .generate_allocator_report()
                    .unwrap()
                    .total_allocated_bytes,
            );
        }
        std::thread::sleep(Duration::from_millis(400));
        crate::playback::LAG_COPY.store(0, std::sync::atomic::Ordering::Relaxed);
        p.h.session().lock().dragging_time = false;
        let lost: Vec<_> = (0..24)
            .filter(|f| !p.worker.saved_in_ram(p.rate.frame_to_time(*f)))
            .collect();
        let kept = (60..84)
            .filter(|f| p.worker.saved_in_ram(p.rate.frame_to_time(*f)))
            .count();
        eprintln!(
            "DRAG full={full} shown=24 missing={lost:?} kept={kept} avg_ms={:.3} peak={peak}",
            (times[23] - times[0]).as_secs_f64() * 1000. / 23.
        );
        let before = p.worker.frames_rendered();
        for f in (0..24).rev() {
            while !p.shows_parked(f) {
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        std::thread::sleep(Duration::from_millis(400));
        let hot = p.worker.frames_rendered();
        p.worker.evict_display();
        let cold = p.worker.frames_rendered();
        for f in (0..24).rev() {
            p.settles(
                f,
                TimeRange::new(p.rate.frame_to_time(f), p.rate.frame_to_time(f + 1)),
            );
        }
        eprintln!(
            "BACK full={full} warm_redrawn={} after_gpu_eviction={}",
            hot - before,
            p.worker.frames_rendered() - cold
        );
    }
}
