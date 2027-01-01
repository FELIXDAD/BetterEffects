mod takes_memory;
use bae_model::Time;
use bae_render::{EffectParams, IRect, testing};
use std::time::Instant;
#[test]
fn sample() {
    let w: i32 = std::env::var("WIDTH").unwrap().parse().unwrap();
    let mode = std::env::var("MODE").unwrap();
    let h = w * 9 / 16;
    let gpu = bae_gpu::testing::shared_context().expect("need graphics backend");
    let installed =
        takes_memory::Installed::new(&[("BAE_AEX_RUNNERS", "1")], &bae_plugin::Notices::default());
    let instance = installed.taking(0);
    let rect = IRect::new(0, 0, w, h);
    let id = bae_render::effect::registry_id("BAE Takes Memory");
    let effect = installed.registries.effects.get(&id).unwrap();
    eprintln!("backend {:?}", gpu.adapter().get_info().device_type);
    let long = mode.ends_with("24");
    let count = if long {
        26
    } else if mode == "slice" {
        15
    } else {
        11
    };
    let color = |index: usize| [0.04 * (1 + index) as f32, 0.4, 0.6, 1.];
    let source: Vec<_> = (0..count)
        .map(|index| {
            let mut src = vec![color(index); (w * h) as usize];
            if long {
                for (j, p) in src.iter_mut().enumerate() {
                    let x = j % 16;
                    let y = (j / w as usize) % 32;
                    *p = [
                        (index + 1) as f32 * 8. / 255.,
                        (x * 12 + index) as f32 / 255.,
                        (y * 6 + index * 4) as f32 / 255.,
                        1.,
                    ];
                }
            }
            testing::upload(&gpu, rect, 1., &src)
                .unwrap()
                .with_content_key(index as u64 + 1)
        })
        .collect();
    assert!(bae_aex::PROBE.set(source).is_ok());
    gpu.wait_idle().unwrap();
    for f in 0..if long { 24 } else { 6 } {
        let n = if long {
            f + 1
        } else {
            5 + if mode == "half" { f / 2 } else { f }
        };
        let t = Time::from_seconds(n as f64 / 30.);
        let params = EffectParams {
            time: t,
            comp_time: t,
            ..EffectParams::new(&instance)
        };
        let input = bae_aex::PROBE.get().unwrap()[n].clone();
        let now = Instant::now();
        let out = testing::render_effect(&gpu, &*effect, &params, &input, rect).unwrap();
        gpu.wait_idle().unwrap();
        let render = now.elapsed().as_secs_f64() * 1000.;
        let pixels = testing::read_pixels(&gpu, &out).unwrap();
        let alloc = gpu
            .device()
            .generate_allocator_report()
            .map(|r| r.total_allocated_bytes);
        eprintln!("RESULT frame={f} render={render:.3} gpu_alloc={alloc:?}");
        assert_eq!(pixels.len(), (w * h) as usize);
        if long {
            let mut packed = Vec::new();
            for (y, row) in pixels.chunks_exact(w as usize).enumerate() {
                for block in row.chunks_exact(16) {
                    for (p, first) in block.iter().zip(&row[..16]) {
                        assert!(p.map(f32::to_bits) == first.map(f32::to_bits));
                    }
                }
                for (x, p) in row[..16].iter().enumerate() {
                    let g = (x * 12 + n) as u8;
                    let expected = [
                        (n * 8) as u8,
                        if mode == "write24" { g ^ 127 } else { g },
                        ((y % 32) * 6 + (n + 1) * 4).min(255) as u8,
                        255,
                    ];
                    for (channel, byte) in p.iter().zip(expected) {
                        assert!(
                            (channel * 255. - byte as f32).abs() < 1.1,
                            "{mode} {f} {x} {y} {p:?} {expected:?}"
                        );
                        packed.extend_from_slice(&channel.to_le_bytes());
                    }
                }
            }
            let path = format!("{mode}-{w}-{f}.bin");
            if std::env::var("LABEL").unwrap() == "base" {
                std::fs::write(path, packed).unwrap();
            } else {
                assert!(std::fs::read(&path).unwrap() == packed, "{path}");
                std::fs::remove_file(path).unwrap();
                eprintln!("EXACT mode={mode} frame={f} pixels={}", pixels.len());
            }
        } else {
            assert!(
                pixels
                    .iter()
                    .all(|p| p.iter().zip(color(n)).all(|(a, b)| (*a - b).abs() < 0.01))
            );
        }
        assert_eq!(installed.drew().len(), f + 1);
    }
}
