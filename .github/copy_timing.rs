#[test]
fn feedback_copy_play() {
    let gpu = bae_gpu::testing::shared_context().unwrap();
    let rate = FrameRate::FPS_60;
    let read_gpu = || {
        gpu.device()
            .generate_allocator_report()
            .unwrap()
            .total_allocated_bytes
    };
    for case in ["plain", "resolution", "focus", "panel"] {
        let mut p = Playing::new(&gpu, rate, 120);
        let _colors = stay_as_in(&p.h.stage);
        let info = bae_motion::query::comp_info(&p.h.stage, &p.path).unwrap();
        p.h.session().lock().play(&info);
        let deadline = crate::tests::hang_deadline();
        for lap in 1..=2 {
            let start = p.worker.frames_rendered();
            let mut peak = 0;
            let mut first = Instant::now();
            let mut last = first;
            let mut intervals = Vec::new();
            for f in 0..120 {
                if lap == 1 {
                    match (case, f) {
                        ("resolution", 46) => p.resolution = [2; 2],
                        ("resolution", 54) => p.resolution = [1; 2],
                        ("focus", 46) => p.worker.go_behind(Duration::from_secs(5), 2 << 30),
                        ("focus", 54) => p.worker.in_front(),
                        ("panel", 46) => p.h.session().lock().selected_items = vec![p.path.clone()],
                        ("panel", 54) => p.h.session().lock().selected_items.clear(),
                        _ => {}
                    }
                }
                if f > 0 {
                    let due = last + Duration::from_secs_f64(1. / 60.);
                    std::thread::sleep(due.saturating_duration_since(Instant::now()));
                }
                while !p.shows(f) {
                    assert!(Instant::now() < deadline, "{}", p.worker.debug_state());
                    std::thread::sleep(Duration::from_micros(300));
                }
                let now = Instant::now();
                if f == 0 {
                    first = now;
                } else {
                    intervals.push((now - last).as_micros());
                }
                last = now;
                peak = peak.max(read_gpu());
            }
            intervals.sort_unstable();
            eprintln!(
                "PLAY {case} lap={lap} rendered={} cache={} epoch={} avg_ms={:.3} median_us={} p95_us={} max_us={} gpu_peak={peak}",
                p.worker.frames_rendered() - start,
                p.worker.cached_in_ram(),
                p.worker.test_epoch(),
                (last - first).as_secs_f64() * 1000. / 119.,
                intervals[59],
                intervals[113],
                intervals[118]
            );
        }
        p.h.session().lock().stop();
    }
}

#[test]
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
