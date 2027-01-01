    #[test]
    fn perf019_cycles() {
        let _alone = limits();
        let gib = 1u64 << 30;
        set_max_percent(80);
        let mut card = GpuMemory {
            used: 0,
            budget: 7 * gib,
            total: 8 * gib,
            beside: None,
        };
        let limit = card.limit();
        let start = Instant::now();
        let mut w = Watcher::default();
        let mut cuts = Vec::new();
        for tick in 0..=240 {
            let before = cache_scale();
            card.used = limit * 7 / 10 + scaled(limit * 36 / 100);
            w.look(card, false, start + TICK * tick);
            if cache_scale() < before {
                cuts.push(tick);
            }
        }
        let count = cuts.len();
        while under_pressure() {
            grow();
        }
        println!("CUTS {count} {cuts:?}");
    }

