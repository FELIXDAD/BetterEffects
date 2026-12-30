use bae_effects::Standalone;
use bae_gpu::{wgpu, GpuContext, GpuContextDescriptor};
use bae_model::{PrimPath, Value};
use bae_render::{EffectParams, GpuImage, IRect, ImageAlpha, RenderEffect};
use std::time::Instant;

fn main() {
    let gpu = GpuContext::new_headless(GpuContextDescriptor::default().with_env()).unwrap();
    println!("{}", gpu.summary());
    let source = input(&gpu, [24, 24]);
    let cases = [
        ("ADBE Tint", 3, 80.0), ("ADBE Tritone", 4, 20.0),
        ("ADBE Easy Levels2", 5, 1.4), ("ADBE Pro Levels2", 6, 1.4),
        ("ADBE Brightness & Contrast 2", 1, 30.0), ("ADBE Exposure2", 3, 0.5)
    ];
    let effects = cases.map(|(name, id, amount)| {
        let fx = bae_effects::get(name).unwrap();
        let inst = RenderEffect {
            path: PrimPath::new("/comps/bench/layers/a/effects/fx").unwrap(),
            effect: name.to_owned(),
            enabled: true,
            params: vec![(id, Value::Float(amount))],
        };
        (fx, inst)
    });
    let mut target = Standalone::new(gpu.clone(), wgpu::TextureFormat::Rgba16Float);
    let mut all = Vec::new();
    for (fx, inst) in &effects {
        let params = EffectParams::new(inst);
        let output = fx.render(&mut target,&params,&source,source.rect).unwrap();
        target.finish().unwrap();
        all.extend(bae_gpu::transfer::read_texture(&gpu,&output.texture).unwrap().data);
    }
    assert_eq!(all.len(), 24*24*8*6);
    std::fs::write(std::env::args_os().nth(1).unwrap(),all).unwrap();
    let mut times = Vec::new();
    for i in 0..31 {
        let start = Instant::now();
        for _ in 0..50 {
            for (fx, inst) in &effects {
                let params = EffectParams::new(inst);
                std::hint::black_box(fx.render(&mut target, &params, &source, source.rect).unwrap());
            }
        }
        let elapsed = start.elapsed().as_micros();
        target.finish().unwrap();
        if i>0 {times.push(elapsed);}
    }
    assert_eq!(gpu.uncaptured_error_count(), 0);
    times.sort_unstable();
    println!("300 effects per frame: median encode us {}, mean us {}",times[15],times.iter().sum::<u128>()/30);
}
