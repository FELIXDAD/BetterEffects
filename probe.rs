#[test]
fn slow_disk_rounds() {
    use crate::disk_frames::DiskFrames;
    use bae_gpu::WarmUp;
    use bae_model::PrimPath;
    use serde_json::json;

    let gpu = bae_gpu::testing::shared_context().unwrap();
    let mut h = super::Harness::new();
    let _colors = stay_as_in(&h.stage);
    let cost: u64 = std::env::var("COST_MS").unwrap().parse().unwrap();
    let disk_on = std::env::var("DISK_ON").unwrap() == "1";
    let count: i64 = std::env::var("N").unwrap().parse().unwrap();
    let rate = FrameRate::FPS_30;
    let range = TimeRange::new(Time::ZERO, rate.frame_to_time(count));
    let comp = PrimPath::new(
        h.run(
            "comp.create",
            json!({"width":1920,"height":1080,"fps":30,"duration":range.end}),
        )["path"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    let solid = h.run(
        "layer.create",
        json!({"comp":comp,"kind":"solid","color":[1.,0.3,0.2,1.],"size":[320,320]}),
    )["path"]
        .clone();
    h.run(
        "attr.set_expression",
        json!({"path":solid,"attr":"transform:rotation","source":"time*101.345"}),
    );
    let root = tempfile::tempdir().unwrap();
    let mut prefs = bae_prefs::Preferences::default();
    let total = 16_u64 << 30;
    prefs.set_installed_ram(total);
    prefs.set("disk.enable_disk_cache", disk_on);
    let store = Arc::new(bae_prefs::PrefsStore::new(prefs));
    let disk = DiskFrames::new(root.path().to_owned(), &store);
    h.resources.insert(store);
    h.resources.insert(disk.clone());
    disk.run(&gpu).unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while disk_on && !disk.enabled() {
        assert!(Instant::now() < deadline, "disk cache not ready");
        std::thread::sleep(Duration::from_millis(10));
    }
    for lap in 1..=if NEW_VERSION && disk_on { 3 } else { 1 } {
        // Cold RAM on each repeat so nothing missing on disk is hidden by RAM.
        let registry = Arc::new(ViewportTextureRegistry::new());
        let mut worker = PlaybackPreview::new(gpu.clone(), registry.clone());
        worker.set_ram_budget(3072 << 20);
        let start = Instant::now();
        for f in 0..count {
            let time = rate.frame_to_time(f);
            let deadline = Instant::now() + Duration::from_secs(40);
            loop {
                for e in registry.snapshot() {
                    if e.texture.is_some() && e.display_handle.is_none() {
                        registry.set_display_handle(e.id, Some(e.id.raw()));
                    }
                }
                let actual = worker.poll(
                    &h.stage,
                    &h.resources,
                    &comp,
                    time,
                    rate,
                    range,
                    true,
                    0,
                    [1; 2],
                    false,
                    &h.ctx,
                );
                if actual.is_some_and(|(_, t, _)| t == time) {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "stalled at {f} {}",
                    worker.debug_state()
                );
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        let elapsed = start.elapsed().as_secs_f64()*1000.0/count as f64;
        worker.stop();
        let rendered=worker.frames_rendered();
        let queued=disk.stored();
        drop(worker);
        let mut stable = 0;
        let mut last = queued;
        while stable < 5 {
            std::thread::sleep(Duration::from_millis(105));
            let have=disk.stored();
            if have==last { stable+=1; } else { stable=0; last=have; }
        }
        eprintln!("RESULT new={} cost={cost} disk={disk_on} n={count} lap={lap} ms={elapsed:.4} rendered={rendered} stored_at_stop={queued} drained={last} read={}", NEW_VERSION, disk.reads());
        if lap==3 { assert_eq!(rendered,0); assert_eq!(last as i64,count); }
    }
}
