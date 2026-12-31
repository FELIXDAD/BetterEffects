mod common;
use bae_effects::get;
use bae_model::{PrimPath, Time, Value, layer_styles::RENDER_ID};
use bae_render::{
    LayerContent, RenderComp, RenderEffect, RenderLayer, RenderRequest, Renderer, RendererConfig,
};
use glam::{DAffine2, DVec2};
use std::time::Instant;

#[test]
fn style_speed() {
    let smoke = std::env::var_os("STYLE_SMOKE").is_some();
    let gpu = common::context().expect("GPU required");
    let info = gpu.adapter_info();
    println!(
        "DEVICE {:?} {:?} {:?}",
        info.name, info.backend, info.device_type
    );
    if !smoke {
        assert!(info.name.contains("5090") && !common::software(&gpu));
        assert_eq!(info.backend, bae_gpu::wgpu::Backend::Dx12);
    }
    let mut renderer = Renderer::with_config(
        gpu,
        RendererConfig {
            frame_cache_bytes: 0,
            layer_cache: false,
            pool_idle_bytes: 512 << 20,
            ..RendererConfig::default()
        },
    );
    renderer
        .effects_mut()
        .register(get(RENDER_ID).unwrap().effect());
    let path = PrimPath::new("/comps/Speed").unwrap();
    let cases = if smoke {
        [(192, 108, 1), (384, 216, 1), (384, 216, 20)]
    } else {
        [(1920, 1080, 1), (3840, 2160, 1), (3840, 2160, 20)]
    };
    for (width, height, layers) in cases {
        let mut comp = RenderComp::new(path.clone(), width, height);
        for j in 0..layers {
            let mut layer = RenderLayer::new(
                path.child(&format!("L{j}")).unwrap(),
                LayerContent::Solid {
                    width: width * 4 / 5,
                    height: height * 4 / 5,
                    color: [0.9, 0.65, 0.3, 0.5],
                },
            );
            layer.transform = DAffine2::from_translation(DVec2::new(
                width as f64 * 0.1,
                height as f64 * (0.05 + 0.01 * j as f64),
            ));
            layer.layer_styles = Some(RenderEffect {
                path: layer.path.child("layer_styles").unwrap(),
                effect: RENDER_ID.into(),
                enabled: true,
                params: vec![
                    (300, Value::Bool(true)),
                    (302, Value::Float(85.)),
                    (305, Value::Color([1.; 4])),
                    (309, Value::Float(0.)),
                    (310, Value::Float(32.)),
                    (311, Value::Float(50.)),
                ],
            });
            comp.layers.push(layer);
        }
        let mut samples = Vec::new();
        let request = RenderRequest::full();
        renderer.wait_idle().unwrap();
        for n in 0..if smoke { 3 } else { 60 } {
            comp.time = Time::from_seconds(n as f64 / 25.);
            for (i, layer) in comp.layers.iter_mut().enumerate() {
                layer.transform.translation.x =
                    width as f64 * 0.1 + ((n * 3 + i * 5) % 13) as f64 - 6.;
            }
            let start = Instant::now();
            let frame = renderer.render_frame(&comp, &request).unwrap();
            renderer.wait_idle().unwrap();
            samples.push(start.elapsed().as_secs_f64() * 1000.);
            assert!(
                !frame.from_cache && frame.warnings.is_empty() && frame.effect_failures.is_empty()
            );
            assert!(frame.stats.effect_texels > 0);
            if n == 0 {
                println!(
                    "STATS {width} {height} {layers} {} {} {}",
                    frame.stats.effect_texels, frame.stats.draws, frame.stats.passes
                );
            }
        }
        let first = samples[0];
        let keep = if smoke { 0 } else { 5 };
        println!("SAMPLES {width} {height} {layers} {samples:.6?}");
        samples[keep..].sort_by(f64::total_cmp);
        let median = samples[keep + (samples.len() - keep) / 2];
        println!("RESULT {width} {height} {layers} {first:.6} {median:.6}");
    }
}
