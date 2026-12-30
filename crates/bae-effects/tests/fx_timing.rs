mod common;
use bae_effects::Standalone;
use bae_model::{FrameRate, Time, Value};
use bae_render::{EffectParams, IRect};
use common::*;

use std::time::Instant;

fn pattern(rect: IRect) -> Pixels {
    Pixels::new(rect, |x, y| {
        let r = x * 255 / (rect.width() as i32 - 1);
        let g = y * 255 / (rect.height() as i32 - 1);
        let b = ((x / 48 + y / 48) & 1) * 128 + ((x * 13 + y * 71 + x * y) % 128);
        let a = ((x.min(rect.x1 - x - 1).min(y).min(rect.y1 - y - 1) - 48) * 4).clamp(0, 255);
        let alpha = a as f32 / 255.;
        [
            r as f32 / 255. * alpha,
            g as f32 / 255. * alpha,
            b as f32 / 255. * alpha,
            alpha,
        ]
    })
}

#[test]
fn cost() {
    use objc2_metal::MTLDevice;
    let gpu = context().unwrap();
    let mem = || {
        // SAFETY: this reads the allocation counter without retaining any handle.
        unsafe {
            gpu.with_hal_device::<bae_gpu::wgpu::hal::api::Metal, _>(|d| {
                d.raw_device().currentAllocatedSize() as u64
            })
        }
        .unwrap()
    };
    let (name, tier, values): (String, String, Vec<(u32, Value)>) =
        serde_json::from_str(&std::env::var("JOB").unwrap()).unwrap();
    let fx = builtin(&name);
    let inst = instance(&name, values);
    let effect = fx.effect();
    let rate = FrameRate::new(25, 1);
    let rect = IRect::from_size(3840, 2160);
    let input = pattern(rect).upload(&gpu, F16);
    let tiny = pattern(IRect::from_size(320, 180)).upload(&gpu, F16);
    gpu.wait_idle().unwrap();
    for (src, frame, measure) in [(&tiny, 35, false), (&input, 36, true)] {
        let time = rate.frame_to_time(frame);
        let p = EffectParams {
            time,
            comp_time: time,
            layer_out: Time::from_seconds(4.),
            layer_duration: Time::from_seconds(4.),
            frame_rate: rate,
            time_step: rate.frame_duration(),
            layer_bounds: src.rect,
            input: bae_render::Store::Whole8,
            whole: true,
            ..EffectParams::new(&inst)
        };
        let mut t = Standalone::new(gpu.clone(), F16);
        let layers = effect
            .layer_dependencies(&p)
            .into_iter()
            .map(|dep| (dep, src.clone()))
            .collect();
        t.set_effect_inputs(layers, vec![]);
        let before = mem();
        let start = Instant::now();
        let result = fx.render(&mut t, &p, src, src.rect).unwrap();
        let encoded = mem();
        t.finish().unwrap();
        let ms = start.elapsed().as_secs_f64() * 1000.;
        let end = mem();
        if measure {
            println!(
                "FRAME\t{name}\t{tier}\t{ms:.6}\t{before}\t{encoded}\t{end}\t{}\t{}",
                t.allocations, t.texels
            );
            assert_eq!(result.texel_size(), [3840, 2160]);
            let raw = bae_gpu::transfer::read_texture(&gpu, &result.texture).unwrap();
            let path = std::env::var("RESULT").unwrap();
            std::fs::write(path, raw.data).unwrap();
        }
    }
}

#[test]
fn byte_layers() {
    let gpu = context().unwrap();
    let dir = std::path::PathBuf::from(std::env::var("PROBES").unwrap());
    let output = std::path::PathBuf::from(std::env::var("OUTPUT").unwrap());
    let jobs: Vec<(String, String, String, Vec<(u32, Value)>)> =
        serde_json::from_slice(&std::fs::read(dir.join("layers.json")).unwrap()).unwrap();
    for (name, input_name, label, params) in jobs {
        let bytes = std::fs::read(dir.join(input_name)).unwrap();
        let rect = IRect::from_size(256, (bytes.len() / 1024) as u32);
        let input = Pixels::new(rect, |x, y| {
            let idx = (y as usize * 256 + x as usize) * 4;
            std::array::from_fn(|i| {
                let v = bytes[idx + i] as f32 / 255.;
                f32::from_bits(v.to_bits() & !0x1fff)
            })
        })
        .upload(&gpu, F16);
        let inst = instance(&name, params);
        let p = EffectParams {
            input: bae_render::Store::Whole8,
            whole: true,
            ..EffectParams::new(&inst)
        };
        let mut target = Standalone::new(gpu.clone(), F16);
        let result = builtin(&name)
            .render(&mut target, &p, &input, rect)
            .unwrap();
        target.finish().unwrap();
        let raw = Pixels::download(&gpu, &result)
            .data
            .into_iter()
            .flat_map(|c| c.map(|v| (v * 255.).round() as u8))
            .collect::<Vec<_>>();
        std::fs::write(output.join(format!("{label}.rgba")), raw).unwrap();
    }
}

#[test]
fn odd_eyes() {
    let gpu = context().unwrap();
    let mut samples = Vec::new();
    for (layout, w, h, horizontal, vertical) in [
        (1, 99, 51, 360., 180.),
        (2, 99, 103, 360., 180.),
        (3, 199, 51, 360., 180.),
        (3, 199, 51, 170., 95.),
    ] {
        let rect = IRect::from_size(w, h);
        let source = Pixels::new(rect, |x, y| {
            let a = ((x * 17 + y * 23) % 31) as f32 / 30.;
            let eye = (layout == 2 && y >= h as i32 / 2) || (layout == 3 && x >= w as i32 / 2);
            [if eye { 0. } else { a }, if eye { a } else { 0. }, a * ((x + y) % 5) as f32, a]
        });
        let result = run(&gpu, F32, builtin("Mettle SkyBox Blur"), vec![
            (2, Value::Float(16.)), (3, Value::Int(layout)),
            (5, Value::Float(horizontal)), (6, Value::Float(vertical)),
        ], &source, rect, 1.);
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                let eye = (layout == 2 && y >= h as i32 / 2) || (layout == 3 && x >= w as i32 / 2);
                let pixel = result.get(x,y);
                assert_eq!(pixel[usize::from(!eye)], 0.);
                for channel in pixel {
                    samples.extend(channel.to_le_bytes());
                }
            }
        }
    }
    std::fs::write(std::env::var("RESULT").unwrap(), samples).unwrap();
}
