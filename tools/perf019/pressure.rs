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
        use crate::cache::{FrameCache,FrameKey};
        let gpu=bae_gpu::testing::shared_context().unwrap();
        let size = 32u64 * 32 * 8;
        let capacity = 512 * size;
        let cache=FrameCache::new(capacity);
        let key = |n|FrameKey::new(1,&crate::FrameRequest::new(n));
        for n in 0..512 {cache.insert(key(n),crate::cache::tests::picture(&gpu),true);}
        let mut refills=0;
        gpu.wait_idle().unwrap();
        let clock=Instant::now();
        for tick in 0..=240 {
            let before = cache_scale();
            card.used = limit * 7 / 10 + scaled(limit * 36 / 100);
            w.look(card, false, start + TICK * tick);
            if cache_scale()!=before {
                let allowed=scaled(capacity);
                cache.set_budget(allowed);
                if cache_scale()>before {
                    for n in 0..(allowed/size) as i64 {
                        if !cache.contains(&key(n)) {
                            cache.insert(key(n),crate::cache::tests::picture(&gpu),true);
                            refills+=1;
                        }
                    }
                }
            }
            if cache_scale() < before {
                cuts.push(tick);
            }
        }
        gpu.wait_idle().unwrap();
        println!("REFILL {refills} {}",clock.elapsed().as_micros());
        let count = cuts.len();
        while under_pressure() {
            grow();
        }
        println!("CUTS {count} {cuts:?}");
    }

